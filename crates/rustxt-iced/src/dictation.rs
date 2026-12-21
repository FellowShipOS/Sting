//! Dictation: speak, and the words are typed where the cursor is.
//!
//! The microphone is recorded with PipeWire's `pw-record` (16 kHz mono, the
//! rate speech recognition wants). When recording stops, the sound is turned
//! into text by:
//!
//! - `whisper`: whisper.cpp's `whisper-cli` with a model from
//!   `~/.local/share/sting/whisper`, on this computer (the default). Sting
//!   can download the model.
//! - `elevenlabs`: ElevenLabs' Scribe over the internet with `curl`, using
//!   the API key kept for read aloud. The key reaches `curl` on its standard
//!   input, never on its command line.
//!
//! The recording is kept in memory and written to Sting's cache folder only
//! while it is being turned into text; it is removed straight after.

use crate::speech::{keys, run, unique, wav, Provider};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The recording's sample rate.
const RATE: u32 = 16_000;
/// Recording stops on its own after this long.
pub const LONGEST: Duration = Duration::from_secs(10 * 60);
/// Shorter than this is taken as nothing said.
const SHORTEST_BYTES: usize = (RATE as usize) * 2 / 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Whisper,
    ElevenLabs,
}

impl Engine {
    pub const ALL: [Engine; 2] = [Engine::Whisper, Engine::ElevenLabs];

    pub fn id(self) -> &'static str {
        match self {
            Engine::Whisper => "whisper",
            Engine::ElevenLabs => "elevenlabs",
        }
    }

    pub fn from_id(id: &str) -> Engine {
        Engine::ALL
            .into_iter()
            .find(|e| e.id() == id.trim())
            .unwrap_or(Engine::Whisper)
    }

    /// The read-aloud provider whose key this engine uses.
    pub fn key_provider(self) -> Option<Provider> {
        match self {
            Engine::Whisper => None,
            Engine::ElevenLabs => Some(Provider::ElevenLabs),
        }
    }
}

impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Engine::Whisper => "Whisper (on this computer)",
            Engine::ElevenLabs => "ElevenLabs",
        })
    }
}

/// The Whisper models Sting offers to download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    pub name: &'static str,
    pub label: &'static str,
}

impl Model {
    pub const ALL: [Model; 4] = [
        Model {
            name: "base.en",
            label: "Base, English (142 MB)",
        },
        Model {
            name: "small.en",
            label: "Small, English, more accurate (466 MB)",
        },
        Model {
            name: "tiny.en",
            label: "Tiny, English, fastest (75 MB)",
        },
        Model {
            name: "base",
            label: "Base, any language (142 MB)",
        },
    ];

    pub fn from_name(name: &str) -> Model {
        Model::ALL
            .into_iter()
            .find(|m| m.name == name.trim())
            .unwrap_or(Model::ALL[0])
    }

    pub fn file_name(self) -> String {
        format!("ggml-{}.bin", self.name)
    }

    pub fn path(self, dir: &Path) -> PathBuf {
        dir.join(self.file_name())
    }

    fn url(self) -> String {
        format!(
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}",
            self.file_name()
        )
    }

    fn english_only(self) -> bool {
        self.name.ends_with(".en")
    }
}

impl std::fmt::Display for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label)
    }
}

/// Everything needed to turn speech into text.
#[derive(Debug, Clone)]
pub struct Setup {
    pub engine: Engine,
    pub model: Model,
    /// ISO 639-1 code such as `en`, or empty to let the engine tell.
    pub language: String,
    pub key: Option<String>,
    pub models_dir: PathBuf,
    pub cache_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Listening,
    Transcribing,
    Done(Result<String, String>),
}

/// One dictation: recording, then turning it into text.
pub struct Dictation {
    phase: Arc<Mutex<Phase>>,
    recorder: Option<Child>,
    sound: Arc<Mutex<Vec<u8>>>,
    reader: Option<std::thread::JoinHandle<String>>,
    started: Instant,
    setup: Setup,
}

impl Dictation {
    /// Start listening.
    pub fn start(setup: Setup) -> Dictation {
        let phase = Arc::new(Mutex::new(Phase::Listening));
        let sound = Arc::new(Mutex::new(Vec::new()));
        let mut dictation = Dictation {
            phase: phase.clone(),
            recorder: None,
            sound: sound.clone(),
            reader: None,
            started: Instant::now(),
            setup,
        };
        let child = Command::new("pw-record")
            .args(["--raw", "--format", "s16", "--channels", "1"])
            .arg("--rate")
            .arg(RATE.to_string())
            .args(["--media-role", "Communication", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(error) => {
                *phase.lock().unwrap() = Phase::Done(Err(missing(error)));
                return dictation;
            }
        };
        let mut stdout = child.stdout.take().expect("piped");
        let mut stderr = child.stderr.take().expect("piped");
        dictation.reader = Some(std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            loop {
                match stdout.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => sound.lock().unwrap().extend_from_slice(&buffer[..n]),
                }
            }
            let mut said = String::new();
            let _ = stderr.read_to_string(&mut said);
            said
        }));
        dictation.recorder = Some(child);
        dictation
    }

    pub fn phase(&self) -> Phase {
        self.phase.lock().unwrap().clone()
    }

    /// How long it has been listening.
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// While listening: whether the recorder stopped on its own (the
    /// microphone went away), or it has listened as long as it may.
    pub fn check(&mut self) {
        if self.phase() != Phase::Listening {
            return;
        }
        let exited = self
            .recorder
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(Some(_))));
        if exited || self.elapsed() >= LONGEST {
            self.finish();
        }
    }

    /// Stop listening and turn what was said into text.
    pub fn finish(&mut self) {
        if self.phase() != Phase::Listening {
            return;
        }
        let ended_by_itself = self.stop_recorder();
        let said = self
            .reader
            .take()
            .and_then(|reader| reader.join().ok())
            .unwrap_or_default();
        let pcm = std::mem::take(&mut *self.sound.lock().unwrap());
        if pcm.len() < SHORTEST_BYTES {
            let error = if ended_by_itself && !said.trim().is_empty() {
                format!("The microphone could not be recorded: {}", said.trim())
            } else if ended_by_itself {
                "The microphone could not be recorded.".to_string()
            } else {
                "Nothing was heard.".to_string()
            };
            *self.phase.lock().unwrap() = Phase::Done(Err(error));
            return;
        }
        *self.phase.lock().unwrap() = Phase::Transcribing;
        let phase = self.phase.clone();
        let setup = self.setup.clone();
        std::thread::spawn(move || {
            let result = transcribe(&setup, &pcm);
            *phase.lock().unwrap() = Phase::Done(result);
        });
    }

    /// Kill the recorder; true when it had already stopped by itself.
    fn stop_recorder(&mut self) -> bool {
        let Some(mut child) = self.recorder.take() else {
            return false;
        };
        let ended = matches!(child.try_wait(), Ok(Some(_)));
        let _ = child.kill();
        let _ = child.wait();
        ended
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        self.stop_recorder();
    }
}

fn missing(error: std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        "Dictation needs pw-record, which isn't installed (package pipewire-bin).".into()
    } else {
        format!("pw-record could not start: {error}")
    }
}

/// Turn 16 kHz mono 16-bit sound into text.
pub fn transcribe(setup: &Setup, pcm: &[u8]) -> Result<String, String> {
    std::fs::create_dir_all(&setup.cache_dir).map_err(|e| e.to_string())?;
    let file = setup
        .cache_dir
        .join(format!("dictation-{}-{}.wav", std::process::id(), unique()));
    std::fs::write(&file, wav(pcm, RATE)).map_err(|e| e.to_string())?;
    let result = match setup.engine {
        Engine::Whisper => whisper(setup, &file),
        Engine::ElevenLabs => elevenlabs(setup, &file),
    };
    let _ = std::fs::remove_file(&file);
    result.map(|text| tidy(&text))
}

fn whisper(setup: &Setup, file: &Path) -> Result<String, String> {
    let model = setup.model.path(&setup.models_dir);
    if !model.is_file() {
        return Err(format!(
            "The Whisper model isn't downloaded yet: Settings → Dictation → Download ({}).",
            setup.model.label
        ));
    }
    let language = if setup.model.english_only() {
        "en".to_string()
    } else if setup.language.trim().is_empty() {
        "auto".to_string()
    } else {
        setup.language.trim().to_string()
    };
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().min(8))
        .unwrap_or(4);
    let mut command = Command::new("whisper-cli");
    command
        .arg("-m")
        .arg(&model)
        .args(["-nt", "-np", "-l", &language, "-t", &threads.to_string()])
        .arg("-f")
        .arg(file);
    let text = run(command, None, "whisper-cli", "whisper.cpp-tools").map_err(|e| {
        if e.contains("isn't installed") {
            "Dictation on this computer needs whisper.cpp's whisper-cli, which isn't installed (package whisper.cpp-tools).".to_string()
        } else {
            e
        }
    })?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

fn elevenlabs(setup: &Setup, file: &Path) -> Result<String, String> {
    let key = setup
        .key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| "Add your ElevenLabs API key in Settings → Dictation.".to_string())?;
    let config = format!(
        "header = \"xi-api-key: {}\"\n",
        key.replace(['"', '\\'], "")
    );
    let mut command = Command::new("curl");
    command
        .args([
            "--silent",
            "--show-error",
            "--fail-with-body",
            "--max-time",
            "120",
            "--config",
            "-",
        ])
        .args(["--form-string", "model_id=scribe_v2"])
        .args(["--form-string", "tag_audio_events=false"])
        .arg("--form")
        .arg(format!("file=@{};type=audio/wav", file.display()));
    let language = setup.language.trim();
    if !language.is_empty() {
        command
            .arg("--form-string")
            .arg(format!("language_code={language}"));
    }
    command.arg("https://api.elevenlabs.io/v1/speech-to-text");
    let answer = run(command, Some(config.as_bytes()), "curl", "curl")?;
    let answer: serde_json::Value = serde_json::from_slice(&answer)
        .map_err(|_| "ElevenLabs' answer could not be read.".to_string())?;
    answer["text"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "ElevenLabs sent no text.".to_string())
}

/// One paragraph: lines joined, spaces evened out, and Whisper's notes for
/// silence such as "[BLANK_AUDIO]" or "(wind blowing)" left out.
pub fn tidy(text: &str) -> String {
    let mut words = Vec::new();
    let mut skipping: Option<char> = None;
    for word in text.split_whitespace() {
        if let Some(close) = skipping {
            if word.ends_with(close) {
                skipping = None;
            }
            continue;
        }
        let close = match word.chars().next() {
            Some('[') => Some(']'),
            Some('(') => Some(')'),
            _ => None,
        };
        if let Some(close) = close {
            if !word.ends_with(close) {
                skipping = Some(close);
            }
            continue;
        }
        words.push(word);
    }
    words.join(" ")
}

/// Text to insert after `before` (what precedes the cursor): a space first
/// when it would otherwise run into the previous word.
pub fn joined(before: Option<char>, text: &str) -> String {
    match before {
        Some(c) if !c.is_whitespace() && !"([{\"'“‘".contains(c) => format!(" {text}"),
        _ => text.to_string(),
    }
}

/// Downloading a Whisper model with `curl`.
pub struct Download {
    pub model: Model,
    child: Child,
    part: PathBuf,
    target: PathBuf,
}

impl Download {
    pub fn start(model: Model, dir: &Path) -> Result<Download, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let target = model.path(dir);
        let part = target.with_extension("bin.part");
        let child = Command::new("curl")
            .args(["--silent", "--show-error", "--fail", "--location"])
            .args(["--retry", "2", "--output"])
            .arg(&part)
            .arg(model.url())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    "Downloading needs curl, which isn't installed.".to_string()
                } else {
                    e.to_string()
                }
            })?;
        Ok(Download {
            model,
            child,
            part,
            target,
        })
    }

    /// Megabytes so far.
    pub fn progress(&self) -> u64 {
        std::fs::metadata(&self.part)
            .map(|m| m.len() / 1_000_000)
            .unwrap_or(0)
    }

    /// `None` while downloading; then whether it worked.
    pub fn poll(&mut self) -> Option<Result<(), String>> {
        let status = self.child.try_wait().ok()??;
        if status.success() {
            Some(std::fs::rename(&self.part, &self.target).map_err(|e| e.to_string()))
        } else {
            let mut said = String::new();
            if let Some(mut stderr) = self.child.stderr.take() {
                let _ = stderr.read_to_string(&mut said);
            }
            let _ = std::fs::remove_file(&self.part);
            Some(Err(format!(
                "The Whisper model could not be downloaded{}",
                if said.trim().is_empty() {
                    ".".to_string()
                } else {
                    format!(": {}", said.trim())
                }
            )))
        }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_file(&self.part);
        }
    }
}

/// The key ElevenLabs dictation uses: the one kept for read aloud.
pub fn key(engine: Engine) -> Option<String> {
    engine.key_provider().and_then(keys::get)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_for_silence_are_left_out() {
        assert_eq!(
            tidy(" Hello there.\n How are you?\n"),
            "Hello there. How are you?"
        );
        assert_eq!(tidy("[BLANK_AUDIO]"), "");
        assert_eq!(
            tidy("(wind blowing) Okay [music playing] then"),
            "Okay then"
        );
    }

    #[test]
    fn a_space_goes_between_words() {
        assert_eq!(joined(Some('d'), "Next."), " Next.");
        assert_eq!(joined(Some(' '), "Next."), "Next.");
        assert_eq!(joined(Some('\n'), "Next."), "Next.");
        assert_eq!(joined(Some('('), "Next."), "Next.");
        assert_eq!(joined(None, "Next."), "Next.");
    }

    #[test]
    fn engines_and_models_round_trip() {
        for engine in Engine::ALL {
            assert_eq!(Engine::from_id(engine.id()), engine);
        }
        assert_eq!(Engine::from_id("nonsense"), Engine::Whisper);
        assert_eq!(
            Model::from_name("small.en").file_name(),
            "ggml-small.en.bin"
        );
        assert_eq!(Model::from_name(""), Model::ALL[0]);
    }
}
