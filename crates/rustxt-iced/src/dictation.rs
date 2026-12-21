//! Dictation: speak, and the words are typed where the cursor is while
//! you talk.
//!
//! The microphone is recorded with PipeWire's `pw-record` (16 kHz mono, the
//! rate speech recognition wants). A worker thread watches how loud it is:
//! when you pause, the phrase just spoken is turned into text and typed;
//! while you are still speaking, Whisper's guess at the phrase so far is
//! shown in the dictation bar, updated about every second. Text comes from:
//!
//! - `whisper`: whisper.cpp's `whisper-cli` with a model from
//!   `~/.local/share/sting/whisper`, on this computer (the default). Sting
//!   can download the model.
//! - `sherpa`: sherpa-onnx's `sherpa-onnx-stream` (FellowshipOS's package)
//!   with NVIDIA's Nemotron Speech Streaming model, on this computer. It
//!   hears word by word: the sound goes straight into it, it says each word
//!   as it is made out, and it ends phrases at pauses itself.
//! - `elevenlabs`: ElevenLabs' Scribe over the internet with `curl`, using
//!   the API key kept for read aloud. The key reaches `curl` on its standard
//!   input, never on its command line. Only finished phrases are sent (no
//!   guesses while speaking): each request is charged.
//!
//! The recording is kept in memory; each phrase is written to Sting's cache
//! folder only while it is being turned into text and removed straight after.

pub use crate::download::Download;
use crate::speech::{keys, run, unique, wav, Provider};
use std::io::Read;
use std::ops::Range;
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
/// Loudness is judged 30 ms at a time.
const FRAME: usize = (RATE as usize) * 30 / 1000;
/// A pause this long ends a phrase.
const PAUSE_FRAMES: usize = 700 / 30;
/// Kept after the last loud frame of a phrase, so word endings aren't cut.
const TAIL_FRAMES: usize = 200 / 30;
/// A phrase longer than this is cut anyway (Whisper hears 30 s at most).
const LONGEST_PHRASE: usize = (RATE as usize) * 20;
/// Silence before anything is said is trimmed to this.
const KEEP_SILENCE: usize = (RATE as usize) / 2;
/// How often the phrase so far is guessed again.
const GUESS_EVERY: Duration = Duration::from_millis(1200);
/// Whisper refuses less than a second of sound; shorter phrases are padded.
const SHORTEST_CLIP: usize = (RATE as usize) * 6 / 5;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Whisper,
    Sherpa,
    ElevenLabs,
}

impl Engine {
    pub const ALL: [Engine; 3] = [Engine::Whisper, Engine::Sherpa, Engine::ElevenLabs];

    pub fn id(self) -> &'static str {
        match self {
            Engine::Whisper => "whisper",
            Engine::Sherpa => "sherpa",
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
            Engine::Whisper | Engine::Sherpa => None,
            Engine::ElevenLabs => Some(Provider::ElevenLabs),
        }
    }
}

impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Engine::Whisper => "Whisper (on this computer)",
            Engine::Sherpa => "Live, word by word (on this computer)",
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

/// The live model: NVIDIA's Nemotron Speech Streaming (English), as
/// sherpa-onnx publishes it. It comes as one archive with test recordings;
/// only the model's files are kept.
pub struct LiveModel;

impl LiveModel {
    pub const LABEL: &str = "Nemotron Speech Streaming, English";
    /// What is downloaded, and what it takes on disk.
    pub const DOWNLOAD_MB: u64 = 464;
    pub const SIZE_MB: u64 = 662;
    const NAME: &str = "nemotron-speech-streaming-en-0.6b-560ms-int8-2026-04-25";
    const FILES: [&str; 4] = [
        "encoder.int8.onnx",
        "decoder.int8.onnx",
        "joiner.int8.onnx",
        "tokens.txt",
    ];

    /// Where it is kept: `~/.local/share/sting/sherpa/<name>`.
    pub fn path(dir: &Path) -> PathBuf {
        dir.join(Self::NAME)
    }

    pub fn installed(dir: &Path) -> bool {
        let path = Self::path(dir);
        Self::FILES.iter().all(|f| path.join(f).is_file())
    }

    fn url() -> String {
        format!(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-{}.tar.bz2",
            Self::NAME
        )
    }
}

/// Start downloading the live model into `dir`.
pub fn download_live(dir: &Path) -> Result<Download, String> {
    Download::start_archive(
        LiveModel::LABEL,
        "The live dictation model",
        &LiveModel::url(),
        &LiveModel::path(dir),
        &LiveModel::FILES,
    )
}

/// The program live dictation runs (FellowshipOS's sherpa-onnx-stream).
pub const LIVE: &str = "sherpa-onnx-stream";

/// Everything needed to turn speech into text.
#[derive(Debug, Clone)]
pub struct Setup {
    pub engine: Engine,
    pub model: Model,
    /// ISO 639-1 code such as `en`, or empty to let the engine tell.
    pub language: String,
    pub key: Option<String>,
    pub models_dir: PathBuf,
    /// Where the live model is kept.
    pub live_dir: PathBuf,
    pub cache_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Listening,
    /// Stopped listening; the last phrase is being turned into text.
    Transcribing,
    /// Finished: an error, or nothing.
    Done(Result<(), String>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stop {
    Finish,
    Cancel,
}

/// What the worker shares with the editor.
struct Shared {
    phase: Phase,
    /// Phrases turned into text, waiting to be typed.
    ready: Vec<String>,
    /// The phrase being spoken, as Whisper guesses it so far.
    guess: String,
    stop: Option<Stop>,
}

/// One dictation: listening, and typing each phrase as it is said.
pub struct Dictation {
    shared: Arc<Mutex<Shared>>,
    recorder: Option<Child>,
    sound: Arc<Mutex<Vec<u8>>>,
    reader: Option<std::thread::JoinHandle<String>>,
    started: Instant,
    /// Live dictation: sherpa-onnx-stream reads the recorder itself.
    live: bool,
}

impl Dictation {
    /// Start listening.
    pub fn start(setup: Setup) -> Dictation {
        let shared = Arc::new(Mutex::new(Shared {
            phase: Phase::Listening,
            ready: Vec::new(),
            guess: String::new(),
            stop: None,
        }));
        let sound = Arc::new(Mutex::new(Vec::new()));
        let mut dictation = Dictation {
            shared: shared.clone(),
            recorder: None,
            sound: sound.clone(),
            reader: None,
            started: Instant::now(),
            live: false,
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
                shared.lock().unwrap().phase = Phase::Done(Err(missing(error)));
                return dictation;
            }
        };
        if setup.engine == Engine::Sherpa {
            dictation.recorder = Some(child);
            dictation.start_live(&setup);
            return dictation;
        }
        let mut stdout = child.stdout.take().expect("piped");
        let mut stderr = child.stderr.take().expect("piped");
        let heard = sound.clone();
        dictation.reader = Some(std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            loop {
                match stdout.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => heard.lock().unwrap().extend_from_slice(&buffer[..n]),
                }
            }
            let mut said = String::new();
            let _ = stderr.read_to_string(&mut said);
            said
        }));
        dictation.recorder = Some(child);
        std::thread::spawn(move || work(&shared, &sound, &setup));
        dictation
    }

    /// Live dictation: the recorder's sound goes straight into
    /// sherpa-onnx-stream, whose lines are read as they come.
    fn start_live(&mut self, setup: &Setup) {
        let fail = |shared: &Mutex<Shared>, error: String| {
            shared.lock().unwrap().phase = Phase::Done(Err(error));
        };
        if !LiveModel::installed(&setup.live_dir) {
            self.stop_recorder();
            return fail(
                &self.shared,
                "The live model isn't downloaded yet: Settings → Dictation → Download.".into(),
            );
        }
        let recorder = self.recorder.as_mut().expect("started");
        let sound = recorder.stdout.take().expect("piped");
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 4))
            .unwrap_or(4);
        let child = Command::new(LIVE)
            .arg(LiveModel::path(&setup.live_dir))
            .arg(threads.to_string())
            .stdin(sound)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(error) => {
                self.stop_recorder();
                return fail(
                    &self.shared,
                    if error.kind() == std::io::ErrorKind::NotFound {
                        "Live dictation needs sherpa-onnx-stream, which isn't installed (package sherpa-onnx-stream).".into()
                    } else {
                        format!("sherpa-onnx-stream could not start: {error}")
                    },
                );
            }
        };
        let stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        // Read as it comes: Debian's onnxruntime writes more notes while
        // loading than a pipe holds, and would stop until they are read.
        // The last line that isn't one of those notes is kept for an error.
        let complaint = std::thread::spawn(move || {
            use std::io::BufRead;
            std::io::BufReader::new(stderr)
                .lines()
                .map_while(Result::ok)
                .filter(|l| !l.contains("Schema error") && !l.trim().is_empty())
                .last()
        });
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let mut heard = false;
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let (kind, text) = line.split_once(' ').unwrap_or((&line, ""));
                let mut shared = shared.lock().unwrap();
                if shared.stop == Some(Stop::Cancel) {
                    break;
                }
                match kind {
                    "PARTIAL" => {
                        shared.guess = text
                            .trim_start_matches(|c: char| c.is_ascii_punctuation() || c == ' ')
                            .to_string()
                    }
                    "FINAL" => {
                        shared.guess.clear();
                        let text = tidy(text);
                        if !text.is_empty() {
                            heard = true;
                            shared.ready.push(text);
                        }
                    }
                    _ => {}
                }
            }
            let status = child.wait();
            let said = complaint.join().ok().flatten();
            let mut shared = shared.lock().unwrap();
            if shared.stop == Some(Stop::Cancel) || matches!(shared.phase, Phase::Done(_)) {
                return;
            }
            shared.guess.clear();
            shared.phase = Phase::Done(match status {
                Ok(s) if !s.success() => Err(format!(
                    "Live dictation stopped: {}",
                    said.as_deref().unwrap_or("sherpa-onnx-stream failed")
                )),
                _ if heard || !shared.ready.is_empty() => Ok(()),
                _ => Err("Nothing was heard.".into()),
            });
        });
        self.live = true;
    }

    pub fn phase(&self) -> Phase {
        self.shared.lock().unwrap().phase.clone()
    }

    /// Phrases ready to be typed, oldest first.
    pub fn take_ready(&mut self) -> Vec<String> {
        std::mem::take(&mut self.shared.lock().unwrap().ready)
    }

    /// The phrase being spoken, as far as it has been made out.
    pub fn guess(&self) -> String {
        self.shared.lock().unwrap().guess.clone()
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

    /// Stop listening; the phrase being spoken is typed too.
    pub fn finish(&mut self) {
        if self.phase() != Phase::Listening {
            return;
        }
        let ended_by_itself = self.stop_recorder();
        if self.live {
            // sherpa-onnx-stream hears the end of the sound, says the last
            // phrase and stops; its reader marks the dictation done.
            let mut shared = self.shared.lock().unwrap();
            if shared.phase == Phase::Listening {
                shared.phase = Phase::Transcribing;
                shared.stop = Some(Stop::Finish);
            }
            let _ = ended_by_itself;
            return;
        }
        let said = self
            .reader
            .take()
            .and_then(|reader| reader.join().ok())
            .unwrap_or_default();
        let length = self.sound.lock().unwrap().len();
        let mut shared = self.shared.lock().unwrap();
        if ended_by_itself && length < SHORTEST_BYTES {
            shared.phase = Phase::Done(Err(if said.trim().is_empty() {
                "The microphone could not be recorded.".to_string()
            } else {
                format!("The microphone could not be recorded: {}", said.trim())
            }));
            shared.stop = Some(Stop::Cancel);
            return;
        }
        shared.phase = Phase::Transcribing;
        shared.stop = Some(Stop::Finish);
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
        self.shared.lock().unwrap().stop = Some(Stop::Cancel);
    }
}

/// Where phrases begin and end, judged by loudness: a phrase ends at a
/// pause of [`PAUSE_FRAMES`] after something loud enough to be speech.
#[derive(Debug, Default)]
pub struct Phrases {
    /// The current phrase begins here (in samples).
    pub start: usize,
    /// Samples judged so far.
    scanned: usize,
    /// The background's loudness, followed slowly upwards.
    noise: Option<f32>,
    /// Where the last loud frame of this phrase ended, once there is one.
    spoken: Option<usize>,
}

impl Phrases {
    /// Judge the sound recorded since last time; the phrase that ended, if
    /// one did.
    pub fn next(&mut self, audio: &[i16]) -> Option<Range<usize>> {
        while self.scanned + FRAME <= audio.len() {
            let frame = &audio[self.scanned..self.scanned + FRAME];
            self.scanned += FRAME;
            let loud =
                (frame.iter().map(|&s| (s as f32) * (s as f32)).sum::<f32>() / FRAME as f32).sqrt();
            let noise = self.noise.get_or_insert(loud);
            if loud < *noise {
                *noise = loud;
            } else {
                *noise += (loud - *noise) * 0.002;
            }
            if loud > (*noise * 3.0).max(250.0) {
                self.spoken = Some(self.scanned);
            }
            match self.spoken {
                Some(end) if self.scanned - end >= PAUSE_FRAMES * FRAME => {
                    return Some(self.cut(end + TAIL_FRAMES * FRAME));
                }
                Some(_) if self.scanned - self.start >= LONGEST_PHRASE => {
                    return Some(self.cut(self.scanned));
                }
                Some(_) => {}
                None if self.scanned - self.start > 10 * KEEP_SILENCE => {
                    self.start = self.scanned - KEEP_SILENCE;
                }
                None => {}
            }
        }
        None
    }

    /// Whether something has been said since the last phrase ended.
    pub fn speaking(&self) -> bool {
        self.spoken.is_some()
    }

    fn cut(&mut self, end: usize) -> Range<usize> {
        let phrase = self.start..end.min(self.scanned);
        self.start = phrase.end;
        self.spoken = None;
        phrase
    }
}

/// The worker: turns phrases into text as they end, and guesses at the
/// one being spoken.
fn work(shared: &Mutex<Shared>, sound: &Mutex<Vec<u8>>, setup: &Setup) {
    let mut audio: Vec<i16> = Vec::new();
    let mut phrases = Phrases::default();
    let mut typed = String::new();
    let mut guessed = (Instant::now(), 0usize);
    let fail = |error: String| {
        let mut shared = shared.lock().unwrap();
        if shared.stop != Some(Stop::Cancel) {
            shared.phase = Phase::Done(Err(error));
        }
    };
    loop {
        let stop = shared.lock().unwrap().stop;
        if stop == Some(Stop::Cancel) {
            return;
        }
        {
            let sound = sound.lock().unwrap();
            let have = audio.len() * 2;
            audio.extend(
                sound[have..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&b| i16::from_le_bytes(b)),
            );
        }
        while let Some(phrase) = phrases.next(&audio) {
            match transcribe_with(setup, &audio[phrase], &typed) {
                Ok(text) => deliver(shared, &mut typed, text),
                Err(error) => return fail(error),
            }
        }
        if stop == Some(Stop::Finish) {
            // The words being spoken when Done was pressed. Silence is never
            // sent: given what came before, Whisper invents a sentence for
            // it. If nothing ever counted as speech (a very quiet
            // microphone), the whole recording is sent as it is.
            let rest = &audio[phrases.start..];
            let unsure = typed.is_empty() && phrases.start == 0;
            if rest.len() * 2 >= SHORTEST_BYTES && (phrases.speaking() || unsure) {
                match transcribe_with(setup, rest, &typed) {
                    Ok(text) => deliver(shared, &mut typed, text),
                    Err(error) => return fail(error),
                }
            }
            let mut shared = shared.lock().unwrap();
            if shared.stop == Some(Stop::Cancel) {
                return;
            }
            shared.guess.clear();
            shared.phase = Phase::Done(if typed.is_empty() && shared.ready.is_empty() {
                Err("Nothing was heard.".into())
            } else {
                Ok(())
            });
            return;
        }
        let now = audio.len();
        if setup.engine == Engine::Whisper
            && phrases.speaking()
            && now - phrases.start >= SHORTEST_CLIP / 2
            && now > guessed.1
            && guessed.0.elapsed() >= GUESS_EVERY
        {
            guessed = (Instant::now(), now);
            if let Ok(text) = transcribe_with(setup, &audio[phrases.start..now], &typed) {
                let mut shared = shared.lock().unwrap();
                // A phrase may have ended meanwhile; its guess is stale.
                if phrases.speaking() {
                    shared.guess = text;
                }
            }
        } else if !phrases.speaking() {
            shared.lock().unwrap().guess.clear();
        }
        std::thread::sleep(Duration::from_millis(120));
    }
}

fn deliver(shared: &Mutex<Shared>, typed: &mut String, text: String) {
    let mut shared = shared.lock().unwrap();
    shared.guess.clear();
    if text.is_empty() || shared.stop == Some(Stop::Cancel) {
        return;
    }
    typed.push(' ');
    typed.push_str(&text);
    shared.ready.push(text);
}

fn missing(error: std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        "Dictation needs pw-record, which isn't installed (package pipewire-bin).".into()
    } else {
        format!("pw-record could not start: {error}")
    }
}

/// Turn one phrase into text, with what came before as context.
fn transcribe_with(setup: &Setup, samples: &[i16], before: &str) -> Result<String, String> {
    let mut pcm: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let padded = (samples.len() + RATE as usize / 5).max(SHORTEST_CLIP);
    pcm.resize(padded * 2, 0);
    let context: String = {
        let chars: Vec<char> = before.trim().chars().collect();
        chars[chars.len().saturating_sub(200)..].iter().collect()
    };
    transcribe_in(setup, &pcm, &context)
}

/// Turn 16 kHz mono 16-bit sound into text; `context` is what was said
/// just before, which helps Whisper carry a sentence across a pause.
fn transcribe_in(setup: &Setup, pcm: &[u8], context: &str) -> Result<String, String> {
    std::fs::create_dir_all(&setup.cache_dir).map_err(|e| e.to_string())?;
    let file = setup
        .cache_dir
        .join(format!("dictation-{}-{}.wav", std::process::id(), unique()));
    std::fs::write(&file, wav(pcm, RATE)).map_err(|e| e.to_string())?;
    let result = match setup.engine {
        Engine::Whisper => whisper(setup, &file, context),
        Engine::Sherpa => Err("Live dictation turns sound into text as it is heard.".into()),
        Engine::ElevenLabs => elevenlabs(setup, &file),
    };
    let _ = std::fs::remove_file(&file);
    result.map(|text| tidy(&text))
}

fn whisper(setup: &Setup, file: &Path, context: &str) -> Result<String, String> {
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
    if !context.is_empty() {
        command.arg("--prompt").arg(context);
    }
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
/// when it would otherwise run into the previous word. Punctuation that ends
/// the previous phrase (live dictation's ". Then it ran") goes right after
/// it.
pub fn joined(before: Option<char>, text: &str) -> String {
    if text.starts_with(['.', ',', '?', '!', ';', ':']) {
        return text.to_string();
    }
    match before {
        Some(c) if !c.is_whitespace() && !"([{\"'“‘".contains(c) => format!(" {text}"),
        _ => text.to_string(),
    }
}

/// Start downloading a Whisper model into `dir`.
pub fn download(model: Model, dir: &Path) -> Result<Download, String> {
    Download::start(
        model.label,
        "The Whisper model",
        vec![(model.url(), model.path(dir))],
    )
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

    /// Quiet hiss, then `parts` of (seconds, loud?).
    fn sound(parts: &[(f32, bool)]) -> Vec<i16> {
        let mut out = Vec::new();
        for &(seconds, loud) in parts {
            for i in 0..(seconds * RATE as f32) as usize {
                let hiss = ((i * 7919) % 61) as i16 - 30;
                let tone = if loud {
                    ((i as f32 * 0.07).sin() * 6000.0) as i16
                } else {
                    0
                };
                out.push(hiss + tone);
            }
        }
        out
    }

    #[test]
    fn a_pause_ends_a_phrase() {
        let audio = sound(&[
            (1.0, false),
            (1.5, true),
            (1.0, false),
            (1.0, true),
            (0.3, false),
        ]);
        let mut phrases = Phrases::default();
        let mut found = Vec::new();
        // Fed a little at a time, as it is recorded.
        for end in (0..=audio.len()).step_by(1600) {
            while let Some(p) = phrases.next(&audio[..end]) {
                found.push(p);
            }
        }
        assert_eq!(found.len(), 1, "{found:?}");
        let first = &found[0];
        let rate = RATE as usize;
        assert!(first.start <= rate, "{first:?}");
        assert!(
            first.end > rate * 5 / 2 && first.end < rate * 3,
            "{first:?}"
        );
        // Still speaking at the end: no pause yet, so no second phrase.
        assert!(phrases.speaking());
        assert_eq!(phrases.start, first.end);
    }

    #[test]
    fn long_silence_is_trimmed() {
        let audio = sound(&[(12.0, false)]);
        let mut phrases = Phrases::default();
        assert_eq!(phrases.next(&audio), None);
        assert!(!phrases.speaking());
        assert!(audio.len() - phrases.start <= 6 * KEEP_SILENCE);
    }

    #[test]
    fn a_space_goes_between_words() {
        assert_eq!(joined(Some('d'), "Next."), " Next.");
        assert_eq!(joined(Some(' '), "Next."), "Next.");
        assert_eq!(joined(Some('\n'), "Next."), "Next.");
        assert_eq!(joined(Some('('), "Next."), "Next.");
        assert_eq!(joined(None, "Next."), "Next.");
        assert_eq!(joined(Some('g'), ". Then it ran"), ". Then it ran");
        assert_eq!(joined(Some('g'), ", and"), ", and");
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
