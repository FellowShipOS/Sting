//! Downloads Sting makes on request: Whisper models for dictation and Piper
//! voices for read aloud. One `curl` fetches every file of an item into
//! `.part` files beside their targets; they are renamed only when all have
//! arrived, so a stopped or failed download never leaves half a file in use.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub struct Download {
    /// The same, as shown to people.
    pub label: String,
    /// "The Whisper model", "The Piper voice": for the error message.
    what: &'static str,
    child: Child,
    /// (part file, target) for each file.
    files: Vec<(PathBuf, PathBuf)>,
}

impl Download {
    /// Start fetching each `(url, target)`.
    pub fn start(
        label: &str,
        what: &'static str,
        files: Vec<(String, PathBuf)>,
    ) -> Result<Download, String> {
        let mut command = Command::new("curl");
        command.args([
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--retry",
            "2",
        ]);
        let mut parts = Vec::new();
        for (url, target) in files {
            if let Some(dir) = target.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let part = part_of(&target);
            command.arg("--output").arg(&part).arg(url);
            parts.push((part, target));
        }
        let child = command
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
            label: label.into(),
            what,
            child,
            files: parts,
        })
    }

    /// Megabytes so far.
    pub fn progress(&self) -> u64 {
        self.bytes() / 1_000_000
    }

    /// Bytes so far.
    pub fn bytes(&self) -> u64 {
        self.files
            .iter()
            .filter_map(|(part, _)| std::fs::metadata(part).ok())
            .map(|m| m.len())
            .sum()
    }

    /// `None` while downloading; then whether it worked.
    pub fn poll(&mut self) -> Option<Result<(), String>> {
        let status = self.child.try_wait().ok()??;
        if status.success() {
            for (part, target) in &self.files {
                if let Err(e) = std::fs::rename(part, target) {
                    self.remove_parts();
                    return Some(Err(e.to_string()));
                }
            }
            Some(Ok(()))
        } else {
            let mut said = String::new();
            if let Some(mut stderr) = self.child.stderr.take() {
                let _ = stderr.read_to_string(&mut said);
            }
            self.remove_parts();
            Some(Err(format!(
                "{} could not be downloaded{}",
                self.what,
                if said.trim().is_empty() {
                    ".".to_string()
                } else {
                    format!(": {}", said.trim())
                }
            )))
        }
    }

    fn remove_parts(&self) {
        for (part, _) in &self.files {
            let _ = std::fs::remove_file(part);
        }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            self.remove_parts();
        }
    }
}

fn part_of(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    target.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_files_sit_beside_their_targets() {
        assert_eq!(
            part_of(Path::new("/v/en_US-amy-medium.onnx.json")),
            PathBuf::from("/v/en_US-amy-medium.onnx.json.part")
        );
    }
}
