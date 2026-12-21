//! Reading aloud.
//!
//! Text is read a sentence at a time. While one sentence plays, the next is
//! being made, so long text starts at once and plays without gaps. Each
//! sentence becomes a WAV file in Sting's cache folder, played with PipeWire's
//! `pw-play`; the folder is removed when reading ends.
//!
//! The voices come from programs already on the computer, or from a service:
//!
//! - `espeak`: `espeak-ng`, the system voice (the default).
//! - `piper`: `piper` with a voice model from `~/.local/share/sting/voices`,
//!   natural and offline.
//! - `elevenlabs` and `speechify`: over the internet with `curl`, using an
//!   API key from the system keyring. The key reaches `curl` on its standard
//!   input, never on its command line.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Espeak,
    Piper,
    ElevenLabs,
    Speechify,
}

impl Provider {
    pub const ALL: [Provider; 4] = [
        Provider::Espeak,
        Provider::Piper,
        Provider::ElevenLabs,
        Provider::Speechify,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Provider::Espeak => "espeak",
            Provider::Piper => "piper",
            Provider::ElevenLabs => "elevenlabs",
            Provider::Speechify => "speechify",
        }
    }

    pub fn from_id(id: &str) -> Provider {
        Provider::ALL
            .into_iter()
            .find(|p| p.id() == id.trim())
            .unwrap_or(Provider::Espeak)
    }

    pub fn needs_key(self) -> bool {
        matches!(self, Provider::ElevenLabs | Provider::Speechify)
    }

    /// What the voice field means for this provider.
    pub fn voice_hint(self) -> &'static str {
        match self {
            Provider::Espeak => "The languages and accents espeak-ng has on this computer",
            Provider::Piper => {
                "Natural voices that work offline; each is downloaded once (about 63 MB)"
            }
            Provider::ElevenLabs => "ElevenLabs' stock voices, and with a key saved, yours",
            Provider::Speechify => {
                "Speechify's recommended voices, and with a key saved, yours and the rest"
            }
        }
    }
}

impl std::fmt::Display for Provider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Provider::Espeak => "System voice (espeak)",
            Provider::Piper => "Piper (offline)",
            Provider::ElevenLabs => "ElevenLabs",
            Provider::Speechify => "Speechify",
        })
    }
}

/// Everything needed to make speech.
#[derive(Debug, Clone)]
pub struct Voice {
    pub provider: Provider,
    pub voice: String,
    /// Percent of normal speed.
    pub speed: u32,
    pub key: Option<String>,
    /// Where Piper's voice models are.
    pub voices_dir: PathBuf,
}

/// The longest piece sent at once; Speechify takes at most 2,000 characters.
const MAX_PIECE: usize = 1500;

/// Text cut into pieces to read one after another: sentences, and lines on
/// their own, joined up while short and split when long.
pub fn pieces(text: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    for line in text.split('\n') {
        let mut sentences = Vec::new();
        let mut current = String::new();
        let chars: Vec<char> = line.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            current.push(c);
            let ends = matches!(c, '.' | '!' | '?' | ';' | ':')
                && chars.get(i + 1).is_none_or(|n| n.is_whitespace());
            if ends || current.len() >= MAX_PIECE {
                sentences.push(std::mem::take(&mut current));
            }
        }
        sentences.push(current);
        // Very short sentences ("Yes.") read better with their neighbour on
        // the same line; a new line always starts a new piece.
        let mut line_pieces: Vec<String> = Vec::new();
        for sentence in sentences {
            let sentence = sentence.trim();
            if sentence.is_empty() || !sentence.chars().any(char::is_alphanumeric) {
                continue;
            }
            match line_pieces.last_mut() {
                Some(last) if last.len() < 40 && last.len() + sentence.len() < MAX_PIECE => {
                    last.push(' ');
                    last.push_str(sentence);
                }
                _ => line_pieces.push(sentence.to_string()),
            }
        }
        pieces.extend(line_pieces);
    }
    pieces
}

/// How far along reading is, for the status bar.
#[derive(Debug, Clone, Default)]
pub struct Status {
    /// The piece playing, from 0.
    pub current: usize,
    pub total: usize,
    pub paused: bool,
    pub done: bool,
    pub error: Option<String>,
}

enum Control {
    Pause,
    Resume,
    Stop,
}

/// Reading in progress. Dropping it stops the reading.
pub struct Reader {
    status: Arc<Mutex<Status>>,
    control: Sender<Control>,
}

impl Reader {
    /// Start reading `text` aloud, using `cache_dir` for the sound files.
    pub fn start(voice: Voice, text: &str, cache_dir: &Path) -> Reader {
        let pieces = pieces(text);
        let status = Arc::new(Mutex::new(Status {
            total: pieces.len(),
            ..Status::default()
        }));
        let (control, commands) = mpsc::channel();
        let dir = cache_dir.join(format!("speech-{}-{}", std::process::id(), unique()));
        let shared = status.clone();
        std::thread::spawn(move || {
            let result = read(&voice, &pieces, &dir, &shared, &commands);
            let _ = std::fs::remove_dir_all(&dir);
            let mut status = shared.lock().unwrap();
            status.done = true;
            if let Err(error) = result {
                status.error = Some(error);
            }
        });
        Reader { status, control }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    pub fn pause(&self, paused: bool) {
        let _ = self.control.send(if paused {
            Control::Pause
        } else {
            Control::Resume
        });
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.control.send(Control::Stop);
    }
}

pub(crate) fn unique() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// The reading thread: make the next piece while this one plays.
fn read(
    voice: &Voice,
    pieces: &[String],
    dir: &Path,
    status: &Mutex<Status>,
    commands: &Receiver<Control>,
) -> Result<(), String> {
    if pieces.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let make = |index: usize| {
        let voice = voice.clone();
        let text = pieces[index].clone();
        let out = dir.join(format!("{index}.wav"));
        std::thread::spawn(move || synthesize(&voice, &text, &out).map(|()| out))
    };
    let mut next = Some(make(0));
    let mut index = 0;
    let mut paused = false;
    while index < pieces.len() {
        let file = next
            .take()
            .expect("a piece is always being made")
            .join()
            .map_err(|_| "making speech stopped unexpectedly".to_string())??;
        if index + 1 < pieces.len() {
            next = Some(make(index + 1));
        }
        status.lock().unwrap().current = index;
        // Play it; a pause stops this piece and plays it again on resume.
        loop {
            while paused {
                match commands.recv() {
                    Ok(Control::Resume) => paused = false,
                    Ok(Control::Pause) => {}
                    Ok(Control::Stop) | Err(_) => return Ok(()),
                }
                status.lock().unwrap().paused = paused;
            }
            let mut player = play(&file)?;
            match wait(&mut player, commands)? {
                Played::Finished => break,
                Played::Paused => {
                    paused = true;
                    status.lock().unwrap().paused = true;
                }
                Played::Stopped => return Ok(()),
            }
        }
        let _ = std::fs::remove_file(&file);
        index += 1;
    }
    Ok(())
}

enum Played {
    Finished,
    Paused,
    Stopped,
}

fn play(file: &Path) -> Result<Child, String> {
    Command::new("pw-play")
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| missing("pw-play", "pipewire-bin", e))
}

fn wait(player: &mut Child, commands: &Receiver<Control>) -> Result<Played, String> {
    loop {
        match commands.try_recv() {
            Ok(Control::Pause) => {
                let _ = player.kill();
                let _ = player.wait();
                return Ok(Played::Paused);
            }
            Ok(Control::Stop) | Err(TryRecvError::Disconnected) => {
                let _ = player.kill();
                let _ = player.wait();
                return Ok(Played::Stopped);
            }
            Ok(Control::Resume) | Err(TryRecvError::Empty) => {}
        }
        if let Some(exit) = player.try_wait().map_err(|e| e.to_string())? {
            if !exit.success() {
                let mut error = String::new();
                if let Some(mut stderr) = player.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut stderr, &mut error);
                }
                return Err(format!("The sound could not be played: {}", error.trim()));
            }
            return Ok(Played::Finished);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn missing(program: &str, package: &str, error: std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        format!("Reading aloud needs {program}, which isn't installed (package {package}).")
    } else {
        format!("{program} could not start: {error}")
    }
}

/// Make speech for `text` into the WAV file `out`.
pub fn synthesize(voice: &Voice, text: &str, out: &Path) -> Result<(), String> {
    match voice.provider {
        Provider::Espeak => espeak(voice, text, out),
        Provider::Piper => piper(voice, text, out),
        Provider::ElevenLabs => elevenlabs(voice, text, out),
        Provider::Speechify => speechify(voice, text, out),
    }
}

pub(crate) fn run(
    mut command: Command,
    input: Option<&[u8]>,
    program: &str,
    package: &str,
) -> Result<Vec<u8>, String> {
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| missing(program, package, e))?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(input).map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        if let Some(message) = service_message(&output.stdout) {
            return Err(message);
        }
        let said = String::from_utf8_lossy(&output.stderr);
        let said = said.trim();
        return Err(format!(
            "{program} failed{}",
            if said.is_empty() {
                String::new()
            } else {
                format!(": {said}")
            }
        ));
    }
    Ok(output.stdout)
}

fn espeak(voice: &Voice, text: &str, out: &Path) -> Result<(), String> {
    let mut command = Command::new("espeak-ng");
    let words_per_minute = 175 * voice.speed / 100;
    command
        .arg("-w")
        .arg(out)
        .arg("-s")
        .arg(words_per_minute.to_string())
        .arg("-v")
        .arg(if voice.voice.trim().is_empty() {
            "en-us"
        } else {
            voice.voice.trim()
        })
        // The text on standard input, so a line starting with "-" is read, not taken as an option.
        .arg("--stdin");
    run(command, Some(text.as_bytes()), "espeak-ng", "espeak-ng").map(drop)
}

/// The Piper voice to use: the named model, or the first one there is.
pub fn piper_model(voice: &Voice) -> Result<PathBuf, String> {
    let name = voice.voice.trim();
    if !name.is_empty() {
        let path = Path::new(name);
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            voice.voices_dir.join(name)
        };
        for candidate in [path.clone(), path.with_extension("onnx")] {
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        return Err(format!("There is no Piper voice {}.", path.display()));
    }
    let mut models: Vec<PathBuf> = std::fs::read_dir(&voice.voices_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "onnx"))
        .collect();
    models.sort();
    models.into_iter().next().ok_or_else(|| {
        format!(
            "Piper has no voices yet: choose one in Settings → Read aloud and press Download, or put a voice (its .onnx and .onnx.json files) in {}.",
            voice.voices_dir.display()
        )
    })
}

fn piper(voice: &Voice, text: &str, out: &Path) -> Result<(), String> {
    let model = piper_model(voice)?;
    if piper_is_mouse_app() {
        return Err(
            "The `piper` on this computer is the app for gaming mice, not Piper \
                    text to speech, so Sting won't start it. Choose another voice, or \
                    install Piper text to speech."
                .into(),
        );
    }
    let mut command = Command::new("piper");
    command
        .arg("--model")
        .arg(&model)
        .arg("--output_file")
        .arg(out)
        .arg("--length_scale")
        .arg(format!("{:.2}", 100.0 / voice.speed.max(1) as f32));
    run(command, Some(text.as_bytes()), "piper", "piper-tts").map(drop)
}

/// Send a JSON body to `url` with `curl`; the headers, key included, go on
/// curl's standard input as its configuration.
fn post(url: &str, headers: &[String], body: &str, out_dir: &Path) -> Result<Vec<u8>, String> {
    let body_file = out_dir.with_extension("json");
    std::fs::write(&body_file, body).map_err(|e| e.to_string())?;
    let mut config = String::new();
    for header in headers {
        config.push_str(&format!(
            "header = \"{}\"\n",
            header.replace('\\', "\\\\").replace('"', "\\\"")
        ));
    }
    let mut command = Command::new("curl");
    command
        .args([
            "--silent",
            "--show-error",
            "--fail-with-body",
            "--max-time",
            "90",
        ])
        .args(["--config", "-", "--request", "POST"])
        .arg("--data-binary")
        .arg(format!("@{}", body_file.display()))
        .arg(url);
    let result = run(command, Some(config.as_bytes()), "curl", "curl");
    let _ = std::fs::remove_file(&body_file);
    result
}

fn key(voice: &Voice) -> Result<&str, String> {
    voice
        .key
        .as_deref()
        .filter(|k| !k.trim().is_empty())
        .map(str::trim)
        .ok_or_else(|| {
            format!(
                "Add your {} API key in Settings → Read aloud.",
                voice.provider
            )
        })
}

fn elevenlabs(voice: &Voice, text: &str, out: &Path) -> Result<(), String> {
    let key = key(voice)?;
    let id = if voice.voice.trim().is_empty() {
        crate::voices::ELEVENLABS_DEFAULT
    } else {
        voice.voice.trim()
    };
    let speed = (voice.speed as f32 / 100.0).clamp(0.7, 1.2);
    let body = serde_json::json!({
        "text": text,
        "model_id": "eleven_multilingual_v2",
        "voice_settings": { "speed": speed },
    });
    let url = format!("https://api.elevenlabs.io/v1/text-to-speech/{id}?output_format=pcm_22050");
    let pcm = post(
        &url,
        &[
            format!("xi-api-key: {key}"),
            "Content-Type: application/json".into(),
        ],
        &body.to_string(),
        out,
    )?;
    std::fs::write(out, wav(&pcm, 22050)).map_err(|e| e.to_string())
}

fn speechify(voice: &Voice, text: &str, out: &Path) -> Result<(), String> {
    let key = key(voice)?;
    let id = if voice.voice.trim().is_empty() {
        crate::voices::SPEECHIFY_DEFAULT
    } else {
        voice.voice.trim()
    };
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let body = serde_json::json!({
        "input": format!(
            "<speak><prosody rate=\"{}\">{escaped}</prosody></speak>",
            speechify_rate(voice.speed)
        ),
        "voice_id": id,
        "audio_format": "wav",
        "output_format": "wav_24000",
    });
    let answer = post(
        "https://api.speechify.ai/v1/audio/speech",
        &[
            format!("Authorization: Bearer {key}"),
            "Content-Type: application/json".into(),
        ],
        &body.to_string(),
        out,
    )?;
    let answer: serde_json::Value = serde_json::from_slice(&answer)
        .map_err(|_| "Speechify's answer could not be read.".to_string())?;
    let audio = answer["audio_data"]
        .as_str()
        .ok_or_else(|| "Speechify sent no audio.".to_string())?;
    let bytes = base64(audio).ok_or_else(|| "Speechify's audio could not be read.".to_string())?;
    std::fs::write(out, bytes).map_err(|e| e.to_string())
}

/// The explanation in a speech service's error answer (curl's
/// `--fail-with-body` leaves it on standard output): Speechify sends
/// `{"error": {"message": …}}`, ElevenLabs `{"detail": {"message": …}}` or
/// `{"detail": "…"}`.
fn service_message(body: &[u8]) -> Option<String> {
    let answer: serde_json::Value = serde_json::from_slice(body).ok()?;
    let said = [
        &answer["error"]["message"],
        &answer["detail"]["message"],
        &answer["detail"],
        &answer["message"],
    ]
    .into_iter()
    .find_map(|v| v.as_str())?
    .trim();
    (!said.is_empty()).then(|| format!("The speech service said: {said}"))
}

/// Whether the `piper` found first in PATH is Debian's `piper` package, a
/// Python app for configuring gaming mice (libratbag), which shares the
/// name with Piper text to speech and would open a window instead of talking.
fn piper_is_mouse_app() -> bool {
    let Some(path) = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join("piper"))
            .find(|p| p.is_file())
    }) else {
        return false;
    };
    let mut head = [0u8; 4096];
    let n = std::fs::File::open(&path)
        .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
        .unwrap_or(0);
    let head = &head[..n];
    head.starts_with(b"#!")
        && (contains(head, b"ratbag")
            || contains(head, b"gi.repository")
            || contains(head, b"piper.application"))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Speechify's SSML rate is a signed change from normal speed, `-50%` at the
/// slowest; a bare `50%` is not a value it knows, and it ignores those.
fn speechify_rate(speed: u32) -> String {
    format!("{:+}%", (speed as i64 - 100).max(-50))
}

/// Mono 16-bit PCM wrapped as a WAV file.
pub(crate) fn wav(pcm: &[u8], rate: u32) -> Vec<u8> {
    let mut file = Vec::with_capacity(pcm.len() + 44);
    let len = pcm.len() as u32;
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + len).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes()); // PCM
    file.extend_from_slice(&1u16.to_le_bytes()); // mono
    file.extend_from_slice(&rate.to_le_bytes());
    file.extend_from_slice(&(rate * 2).to_le_bytes());
    file.extend_from_slice(&2u16.to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&len.to_le_bytes());
    file.extend_from_slice(pcm);
    file
}

/// Standard base64, padding and line breaks allowed.
fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// API keys, kept in the system keyring (Secret Service) with `secret-tool`.
pub mod keys {
    use super::{run, Provider};
    use std::process::Command;

    fn attributes(provider: Provider) -> [&'static str; 4] {
        ["application", "sting", "provider", provider.id()]
    }

    pub fn get(provider: Provider) -> Option<String> {
        let mut command = Command::new("secret-tool");
        command.arg("lookup").args(attributes(provider));
        let key = run(command, None, "secret-tool", "libsecret-tools").ok()?;
        let key = String::from_utf8(key).ok()?.trim().to_string();
        (!key.is_empty()).then_some(key)
    }

    pub fn set(provider: Provider, key: &str) -> Result<(), String> {
        let mut command = Command::new("secret-tool");
        command
            .arg("store")
            .arg(format!("--label=Sting: {provider} API key"))
            .args(attributes(provider));
        run(
            command,
            Some(key.trim().as_bytes()),
            "secret-tool",
            "libsecret-tools",
        )
        .map(drop)
    }

    pub fn remove(provider: Provider) -> Result<(), String> {
        let mut command = Command::new("secret-tool");
        command.arg("clear").args(attributes(provider));
        run(command, None, "secret-tool", "libsecret-tools").map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_read_a_sentence_at_a_time() {
        let text = "This is the first sentence of a longer paragraph. And here is a second one!\nA line\n\n- a list item with no full stop";
        assert_eq!(
            pieces(text),
            vec![
                "This is the first sentence of a longer paragraph.",
                "And here is a second one!",
                "A line",
                "- a list item with no full stop",
            ]
        );
    }

    #[test]
    fn short_sentences_join_and_symbols_are_skipped() {
        assert_eq!(pieces("Yes. No. ---\n\n***"), vec!["Yes. No."]);
        // A decimal point does not end a sentence.
        assert_eq!(pieces("It costs 3.50 today."), vec!["It costs 3.50 today."]);
    }

    #[test]
    fn long_text_is_split() {
        let long = "word ".repeat(1000);
        assert!(pieces(&long).iter().all(|p| p.len() <= MAX_PIECE));
    }

    #[test]
    fn base64_decodes() {
        assert_eq!(base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64("aGVs\nbG8gd29y\nbGQ=").unwrap(), b"hello world");
        assert!(base64("not*base64").is_none());
    }

    #[test]
    fn pcm_gets_a_wav_header() {
        let file = wav(&[0, 0, 1, 0], 22050);
        assert_eq!(&file[0..4], b"RIFF");
        assert_eq!(&file[8..12], b"WAVE");
        assert_eq!(file.len(), 48);
        assert_eq!(u32::from_le_bytes(file[24..28].try_into().unwrap()), 22050);
    }

    #[test]
    fn service_errors_are_explained() {
        let speechify = br#"{"error":{"code":"payment_required","message":"Insufficient credits."},"request_id":"r"}"#;
        assert_eq!(
            service_message(speechify).as_deref(),
            Some("The speech service said: Insufficient credits.")
        );
        let elevenlabs = br#"{"detail":{"status":"quota_exceeded","message":"Out of quota."}}"#;
        assert_eq!(
            service_message(elevenlabs).as_deref(),
            Some("The speech service said: Out of quota.")
        );
        assert_eq!(service_message(b"not json"), None);
        assert_eq!(service_message(b"RIFF...."), None);
    }

    #[test]
    fn speechify_rate_is_a_signed_change() {
        assert_eq!(speechify_rate(50), "-50%");
        assert_eq!(speechify_rate(100), "+0%");
        assert_eq!(speechify_rate(150), "+50%");
        assert_eq!(speechify_rate(200), "+100%");
    }

    #[test]
    fn providers_round_trip() {
        for provider in Provider::ALL {
            assert_eq!(Provider::from_id(provider.id()), provider);
        }
        assert_eq!(Provider::from_id("nonsense"), Provider::Espeak);
    }
}
