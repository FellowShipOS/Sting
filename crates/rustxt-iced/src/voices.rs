//! The voices offered in Settings → Read aloud → Which voice.
//!
//! Each provider has a built-in list so the menu is never empty: the system
//! voice lists what `espeak-ng --voices` has, Piper the common English voices
//! (and any already in the voices folder), ElevenLabs its stock voices and
//! Speechify its recommended ones. With a key saved, Sting also asks
//! ElevenLabs or Speechify for the account's list (listing voices costs no
//! credits), which adds the voices made or saved there; a copy is kept in
//! the cache folder for a day.

use crate::speech::{run, Provider};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VoiceChoice {
    /// What the settings store and the provider is given.
    pub id: String,
    pub label: String,
}

impl std::fmt::Display for VoiceChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

fn choice(id: &str, label: &str) -> VoiceChoice {
    VoiceChoice {
        id: id.into(),
        label: label.into(),
    }
}

/// ElevenLabs' stock voices (the "premade" ones every account has).
const ELEVENLABS: [(&str, &str); 21] = [
    ("EXAVITQu4vr4xnSDxMaL", "Sarah · American woman"),
    ("hpp4J3VqNfWAUOO0d1Us", "Bella · American woman"),
    ("XrExE9yKIg1WjnnlVkGX", "Matilda · American woman"),
    ("cgSgspJ2msm6clMCkdW9", "Jessica · American woman"),
    ("FGY2WhTYpPnrIDTdsKH5", "Laura · American woman"),
    ("Xb7hH8MSUJpSbSDYk0k2", "Alice · British woman"),
    ("pFZP5JQG7iQjIQuC4Bku", "Lily · British woman"),
    ("SAz9YHcvj6GT2YYXdXww", "River · American, neutral"),
    ("nPczCjzI2devNBz1zQrb", "Brian · American man"),
    ("iP95p4xoKVk53GoZ742B", "Chris · American man"),
    ("cjVigY5qzO86Huf0OWal", "Eric · American man"),
    ("CwhRBWXzGAHq8TQ4Fs17", "Roger · American man"),
    ("bIHbv24MWmeRgasZH58o", "Will · American man"),
    ("TX3LPaxmHKxFdv7VOQHJ", "Liam · American man"),
    ("pqHfZKP75CvOlQylNhV4", "Bill · American man"),
    ("pNInz6obpgDQGcFmaJgB", "Adam · American man"),
    ("N2lVS1w4EtoT3dr4eOWO", "Callum · American man"),
    ("SOYHLrjzK2X1ezoPC6cr", "Harry · American man"),
    ("JBFqnCBsd6RMkjVDRZzb", "George · British man"),
    ("onwK4e9ZLuTAKqWW03F9", "Daniel · British man"),
    ("IKne3meq5aSn9XLyUdCD", "Charlie · Australian man"),
];

/// The ElevenLabs voice used when none is chosen.
pub const ELEVENLABS_DEFAULT: &str = "EXAVITQu4vr4xnSDxMaL";

/// Speechify's recommended voices that its default model (Simba 3.0) speaks.
const SPEECHIFY: [(&str, &str); 4] = [
    ("george", "George · American man"),
    ("henry", "Henry · American man"),
    ("oliver", "Oliver · American man"),
    ("carly", "Carly · American woman"),
];

/// The Speechify voice used when none is chosen.
pub const SPEECHIFY_DEFAULT: &str = "george";

/// Common English Piper voices, all "medium" quality (about 63 MB each).
const PIPER: [(&str, &str); 14] = [
    ("en_US-amy-medium", "Amy · American woman"),
    ("en_US-lessac-medium", "Lessac · American woman"),
    ("en_US-kristin-medium", "Kristin · American woman"),
    ("en_US-hfc_female-medium", "HFC · American woman"),
    ("en_US-ryan-medium", "Ryan · American man"),
    ("en_US-joe-medium", "Joe · American man"),
    ("en_US-john-medium", "John · American man"),
    ("en_US-norman-medium", "Norman · American man"),
    ("en_US-hfc_male-medium", "HFC · American man"),
    ("en_GB-alba-medium", "Alba · Scottish woman"),
    ("en_GB-cori-medium", "Cori · British woman"),
    ("en_GB-jenny_dioco-medium", "Jenny · British woman"),
    ("en_GB-alan-medium", "Alan · British man"),
    ("en_GB-northern_english_male-medium", "Northern English man"),
];

/// Where a Piper voice comes from: the rhasspy/piper-voices repository on
/// Hugging Face, `<language family>/<locale>/<speaker>/<quality>/<name>.onnx`
/// and its `.onnx.json` beside it.
pub fn piper_urls(name: &str) -> Option<[String; 2]> {
    let mut parts = name.splitn(3, '-');
    let (locale, speaker, quality) = (parts.next()?, parts.next()?, parts.next()?);
    let family = locale.split('_').next()?;
    if family.is_empty() || speaker.is_empty() || quality.is_empty() {
        return None;
    }
    let base = format!(
        "https://huggingface.co/rhasspy/piper-voices/resolve/main/{family}/{locale}/{speaker}/{quality}/{name}.onnx"
    );
    Some([base.clone(), format!("{base}.json")])
}

/// The model and its settings file for a Piper voice in `dir`.
pub fn piper_files(name: &str, dir: &Path) -> [PathBuf; 2] {
    [
        dir.join(format!("{name}.onnx")),
        dir.join(format!("{name}.onnx.json")),
    ]
}

/// The size of a listed Piper voice's model, in bytes, for the progress bar.
pub fn piper_size(name: &str) -> Option<u64> {
    let size = match name {
        "en_US-amy-medium" => 63221984,
        "en_US-lessac-medium" => 63201294,
        "en_US-kristin-medium" => 63531379,
        "en_US-hfc_female-medium" => 63221984,
        "en_US-ryan-medium" => 63221984,
        "en_US-joe-medium" => 63221984,
        "en_US-john-medium" => 63531379,
        "en_US-norman-medium" => 63531379,
        "en_US-hfc_male-medium" => 63221984,
        "en_GB-alba-medium" => 63221984,
        "en_GB-cori-medium" => 63221984,
        "en_GB-jenny_dioco-medium" => 63221984,
        "en_GB-alan-medium" => 63221984,
        "en_GB-northern_english_male-medium" => 63221984,
        _ => return None,
    };
    Some(size)
}

pub fn piper_label(name: &str) -> Option<&'static str> {
    PIPER.iter().find(|(id, _)| *id == name).map(|(_, l)| *l)
}

/// Whether a Piper voice is in `dir`, model and settings both.
pub fn piper_installed(name: &str, dir: &Path) -> bool {
    piper_files(name, dir).iter().all(|f| f.is_file())
}

/// The voices to offer for `provider` without asking anyone over the
/// internet. For Piper, `voices_dir` adds the voices already there.
pub fn built_in(provider: Provider, voices_dir: &Path) -> Vec<VoiceChoice> {
    match provider {
        Provider::Espeak => espeak_voices(),
        Provider::Piper => {
            let mut list: Vec<VoiceChoice> =
                PIPER.iter().map(|(id, label)| choice(id, label)).collect();
            let mut own: Vec<String> = std::fs::read_dir(voices_dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    name.strip_suffix(".onnx").map(str::to_string)
                })
                .filter(|name| piper_label(name).is_none())
                .collect();
            own.sort();
            list.extend(own.iter().map(|name| choice(name, name)));
            list
        }
        Provider::ElevenLabs => ELEVENLABS.iter().map(|(i, l)| choice(i, l)).collect(),
        Provider::Speechify => SPEECHIFY.iter().map(|(i, l)| choice(i, l)).collect(),
    }
}

/// The voices `espeak-ng` has, English first; the MBROLA voices are left
/// out, since they need packages that are rarely installed.
fn espeak_voices() -> Vec<VoiceChoice> {
    let fallback = || {
        vec![
            choice("en-us", "English (America)"),
            choice("en-gb", "English (Great Britain)"),
        ]
    };
    let Ok(output) = Command::new("espeak-ng").arg("--voices").output() else {
        return fallback();
    };
    let list = parse_espeak(&String::from_utf8_lossy(&output.stdout));
    if list.is_empty() {
        fallback()
    } else {
        list
    }
}

fn parse_espeak(listing: &str) -> Vec<VoiceChoice> {
    let mut list: Vec<VoiceChoice> = Vec::new();
    for line in listing.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [_, language, _, name, file, ..] = fields[..] else {
            continue;
        };
        if file.starts_with("mb/") || language == "variant" {
            continue;
        }
        if list.iter().any(|c| c.id == language) {
            continue;
        }
        list.push(choice(language, &name.replace('_', " ")));
    }
    list.sort_by_key(|c| (!c.id.starts_with("en"), c.label.to_lowercase()));
    list
}

/// A saved copy of the account's list, if it is less than a day old.
pub fn cached(provider: Provider, cache_dir: &Path) -> Option<Vec<VoiceChoice>> {
    let file = cache_file(provider, cache_dir);
    let age = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())?;
    if age > Duration::from_secs(24 * 60 * 60) {
        return None;
    }
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

fn cache_file(provider: Provider, cache_dir: &Path) -> PathBuf {
    cache_dir.join(format!("voices-{}.json", provider.id()))
}

/// Ask the service for the account's voices and keep a copy. Blocking: run
/// it off the interface thread.
pub fn fetch(provider: Provider, key: &str, cache_dir: &Path) -> Result<Vec<VoiceChoice>, String> {
    let list = match provider {
        Provider::ElevenLabs => {
            let body = get(
                "https://api.elevenlabs.io/v1/voices",
                &format!("xi-api-key: {key}"),
            )?;
            parse_elevenlabs(&body)?
        }
        Provider::Speechify => {
            let mut all = Vec::new();
            let mut cursor: Option<String> = None;
            // At most ten pages of 200: the shared catalogue is large.
            for _ in 0..10 {
                let mut url = "https://api.speechify.ai/v1/voices?limit=200".to_string();
                if let Some(c) = &cursor {
                    url.push_str("&cursor=");
                    url.push_str(&percent_encode(c));
                }
                let body = get(&url, &format!("Authorization: Bearer {key}"))?;
                let (page, next) = parse_speechify(&body)?;
                all.extend(page);
                match next {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }
            order_speechify(all)
        }
        Provider::Espeak | Provider::Piper => return Ok(Vec::new()),
    };
    let _ = std::fs::create_dir_all(cache_dir);
    if let Ok(json) = serde_json::to_vec(&list) {
        let _ = std::fs::write(cache_file(provider, cache_dir), json);
    }
    Ok(list)
}

fn get(url: &str, header: &str) -> Result<Vec<u8>, String> {
    let config = format!(
        "header = \"{}\"\n",
        header.replace('\\', "\\\\").replace('"', "\\\"")
    );
    let mut command = Command::new("curl");
    command
        .args(["--silent", "--show-error", "--fail-with-body"])
        .args(["--max-time", "30", "--config", "-"])
        .arg(url);
    run(command, Some(config.as_bytes()), "curl", "curl")
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn describe(name: &str, accent: &str, gender: &str) -> String {
    let who = match gender {
        "female" => "woman",
        "male" => "man",
        _ => "",
    };
    let accent = accent.trim_start_matches("en-").replace('-', " ");
    let accent = {
        let mut c = accent.chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect::<String>())
            .unwrap_or_default()
    };
    match (accent.is_empty(), who.is_empty()) {
        (true, true) => name.to_string(),
        (false, true) => format!("{name} · {accent}"),
        (true, false) => format!("{name} · {who}"),
        (false, false) => format!("{name} · {accent} {who}"),
    }
}

fn parse_elevenlabs(body: &[u8]) -> Result<Vec<VoiceChoice>, String> {
    let answer: serde_json::Value = serde_json::from_slice(body)
        .map_err(|_| "ElevenLabs' list of voices could not be read.".to_string())?;
    let voices = answer["voices"]
        .as_array()
        .ok_or_else(|| "ElevenLabs sent no list of voices.".to_string())?;
    let mut own = Vec::new();
    let mut stock = Vec::new();
    for v in voices {
        let (Some(id), Some(name)) = (v["voice_id"].as_str(), v["name"].as_str()) else {
            continue;
        };
        let name = name.split(" - ").next().unwrap_or(name).trim();
        let labels = &v["labels"];
        let label = describe(
            name,
            labels["accent"].as_str().unwrap_or(""),
            labels["gender"].as_str().unwrap_or(""),
        );
        if v["category"].as_str() == Some("premade") {
            stock.push(choice(id, &label));
        } else {
            own.push(choice(id, &format!("{label} (yours)")));
        }
    }
    own.sort_by_key(|c| c.label.to_lowercase());
    stock.sort_by_key(|c| c.label.to_lowercase());
    own.extend(stock);
    Ok(own)
}

/// One page of Speechify's voices that its default model speaks, as
/// (choice, personal, staff-pick rank, locale), and the next page's cursor.
type SpeechifyVoice = (VoiceChoice, bool, Option<u64>, String);

fn parse_speechify(body: &[u8]) -> Result<(Vec<SpeechifyVoice>, Option<String>), String> {
    let answer: serde_json::Value = serde_json::from_slice(body)
        .map_err(|_| "Speechify's list of voices could not be read.".to_string())?;
    // Older API versions answered with a bare list.
    let (voices, next) = match answer.as_array() {
        Some(list) => (list.clone(), None),
        None => (
            answer["voices"]
                .as_array()
                .cloned()
                .ok_or_else(|| "Speechify sent no list of voices.".to_string())?,
            answer["has_more"]
                .as_bool()
                .unwrap_or(false)
                .then(|| answer["next_cursor"].as_str().map(str::to_string))
                .flatten(),
        ),
    };
    let mut page = Vec::new();
    for v in voices {
        let (Some(id), Some(name)) = (v["id"].as_str(), v["display_name"].as_str()) else {
            continue;
        };
        let speaks_default = v["models"].as_array().is_none_or(|models| {
            models
                .iter()
                .any(|m| m["name"].as_str() == Some("simba-3.0"))
        });
        let personal = v["type"].as_str() == Some("personal");
        if !speaks_default && !personal {
            continue;
        }
        let locale = v["locale"].as_str().unwrap_or("").to_string();
        let accent = match locale.as_str() {
            "en-US" => "American",
            "en-GB" => "British",
            "en-AU" => "Australian",
            "en-IN" => "Indian",
            other => other,
        };
        let mut label = describe(name, accent, v["gender"].as_str().unwrap_or(""));
        if personal {
            label.push_str(" (yours)");
        }
        page.push((
            choice(id, &label),
            personal,
            v["staff_pick_rank"].as_u64(),
            locale,
        ));
    }
    Ok((page, next))
}

/// Yours first, then the recommended English voices, then the other English
/// ones, then the rest.
fn order_speechify(mut all: Vec<SpeechifyVoice>) -> Vec<VoiceChoice> {
    all.sort_by_key(|(c, personal, rank, locale)| {
        (
            !personal,
            !locale.starts_with("en"),
            rank.is_none(),
            *rank,
            c.label.to_lowercase(),
        )
    });
    let mut seen = std::collections::HashSet::new();
    all.into_iter()
        .map(|(c, ..)| c)
        .filter(|c| seen.insert(c.id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piper_voices_come_from_hugging_face() {
        let [model, config] = piper_urls("en_GB-northern_english_male-medium").unwrap();
        assert_eq!(
            model,
            "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_GB/northern_english_male/medium/en_GB-northern_english_male-medium.onnx"
        );
        assert_eq!(config, format!("{model}.json"));
        assert!(piper_urls("custom").is_none());
        for (name, _) in PIPER {
            assert!(piper_urls(name).is_some(), "{name}");
            assert!(piper_size(name).is_some(), "{name}");
        }
    }

    #[test]
    fn espeak_listing_is_read() {
        let listing =
            "Pty Language       Age/Gender VoiceName          File                 Other Languages
 2  en-gb           --/M      English_(Great_Britain) gmw/en               (en 2)
 5  en-us           --/F      us-mbrola-1        mb/mb-us1            (en 8)
 2  en-us           --/M      English_(America)  gmw/en-US            (en 3)
 5  variant         --/M      Storm              !v/Storm             (en-us 5)
 5  de              --/M      German             gmw/de
";
        let list = parse_espeak(listing);
        let ids: Vec<&str> = list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["en-us", "en-gb", "de"]);
        assert_eq!(list[0].label, "English (America)");
    }

    #[test]
    fn elevenlabs_list_puts_yours_first() {
        let body = br#"{"voices":[
            {"voice_id":"a","name":"Sarah - Mature","category":"premade","labels":{"accent":"american","gender":"female"}},
            {"voice_id":"b","name":"Narrator","category":"cloned","labels":{}}]}"#;
        let list = parse_elevenlabs(body).unwrap();
        assert_eq!(list[0], choice("b", "Narrator (yours)"));
        assert_eq!(list[1], choice("a", "Sarah · American woman"));
    }

    #[test]
    fn speechify_list_keeps_what_the_default_model_speaks() {
        let body = br#"{"has_more":true,"next_cursor":"c1","voices":[
            {"id":"george","display_name":"George","gender":"male","locale":"en-US","type":"shared","staff_pick_rank":5,"models":[{"name":"simba-3.0","languages":[]}]},
            {"id":"harper_32","display_name":"Harper","gender":"female","locale":"en-US","type":"shared","models":[{"name":"simba-3.5","languages":[]}]},
            {"id":"me","display_name":"Me","gender":"not_specified","locale":"en-US","type":"personal","models":[]}]}"#;
        let (page, next) = parse_speechify(body).unwrap();
        assert_eq!(next.as_deref(), Some("c1"));
        let list = order_speechify(page);
        let ids: Vec<&str> = list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["me", "george"]);
        assert_eq!(list[1].label, "George · American man");
    }

    #[test]
    fn cursors_are_encoded() {
        assert_eq!(percent_encode("a+b/c="), "a%2Bb%2Fc%3D");
    }
}
