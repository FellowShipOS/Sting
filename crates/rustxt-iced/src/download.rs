//! Downloads Sting makes on request: Whisper and sherpa-onnx models for
//! dictation and Piper voices for read aloud. One `curl` fetches every file
//! of an item into `.part` files beside their targets, or a `.tar.bz2`
//! archive is unpacked into a `.part` folder as it arrives; they are renamed
//! only when all is there, so a stopped or failed download never leaves half
//! a file in use.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub struct Download {
    /// The same, as shown to people.
    pub label: String,
    /// "The Whisper model", "The Piper voice": for the error message.
    what: &'static str,
    child: Child,
    /// `tar`, unpacking what `curl` fetches, for an archive.
    unpacker: Option<Child>,
    /// (part file or folder, target) for each file.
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
            unpacker: None,
            files: parts,
        })
    }

    /// Start fetching the `.tar.bz2` at `url` and unpacking, from its one
    /// top folder, the files named `keep` into the folder `target`.
    pub fn start_archive(
        label: &str,
        what: &'static str,
        url: &str,
        target: &Path,
        keep: &[&str],
    ) -> Result<Download, String> {
        let part = part_of(target);
        let _ = std::fs::remove_dir_all(&part);
        std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
        let missing = |e: std::io::Error, tool: &str| {
            if e.kind() == std::io::ErrorKind::NotFound {
                format!("Downloading needs {tool}, which isn't installed.")
            } else {
                e.to_string()
            }
        };
        let mut child = Command::new("curl")
            .args(["--silent", "--show-error", "--fail", "--location"])
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| missing(e, "curl"))?;
        let stream = child.stdout.take().expect("piped");
        let unpacker = Command::new("tar")
            .args([
                "--extract",
                "--bzip2",
                "--file",
                "-",
                "--strip-components=1",
            ])
            .arg("--directory")
            .arg(&part)
            .arg("--wildcards")
            .args(keep.iter().map(|name| format!("*/{name}")))
            .stdin(stream)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        let unpacker = match unpacker {
            Ok(unpacker) => unpacker,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_dir_all(&part);
                return Err(missing(e, "tar (with bzip2)"));
            }
        };
        Ok(Download {
            label: label.into(),
            what,
            child,
            unpacker: Some(unpacker),
            files: vec![(part, target.to_path_buf())],
        })
    }

    /// Megabytes so far.
    pub fn progress(&self) -> u64 {
        self.bytes() / 1_000_000
    }

    /// Bytes so far.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|(part, _)| size(part)).sum()
    }

    /// `None` while downloading; then whether it worked.
    pub fn poll(&mut self) -> Option<Result<(), String>> {
        let mut status = self.child.try_wait().ok()??;
        if let Some(unpacker) = &mut self.unpacker {
            let unpacked = unpacker.try_wait().ok()??;
            if status.success() && !unpacked.success() {
                status = unpacked;
                self.child.stderr = unpacker.stderr.take();
            }
        }
        if status.success() {
            for (part, target) in &self.files {
                if target.is_dir() {
                    let _ = std::fs::remove_dir_all(target);
                }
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
            if part.is_dir() {
                let _ = std::fs::remove_dir_all(part);
            } else {
                let _ = std::fs::remove_file(part);
            }
        }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        let running = matches!(self.child.try_wait(), Ok(None))
            || self
                .unpacker
                .as_mut()
                .is_some_and(|u| matches!(u.try_wait(), Ok(None)));
        if running {
            let _ = self.child.kill();
            let _ = self.child.wait();
            if let Some(unpacker) = &mut self.unpacker {
                let _ = unpacker.kill();
                let _ = unpacker.wait();
            }
            self.remove_parts();
        }
    }
}

/// The bytes in a file, or in the files of a folder.
fn size(path: &Path) -> u64 {
    match std::fs::read_dir(path) {
        Ok(entries) => entries.flatten().map(|e| size(&e.path())).sum(),
        Err(_) => std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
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

    fn wait(download: &mut Download) -> Result<(), String> {
        for _ in 0..200 {
            if let Some(result) = download.poll() {
                return result;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the download never ended");
    }

    #[test]
    fn an_archive_is_unpacked_keeping_only_what_is_asked() {
        let dir = std::env::temp_dir().join(format!("sting-archive-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let top = dir.join("src/model-v1");
        std::fs::create_dir_all(top.join("test_wavs")).unwrap();
        std::fs::write(top.join("encoder.onnx"), "encoder").unwrap();
        std::fs::write(top.join("tokens.txt"), "tokens").unwrap();
        std::fs::write(top.join("test_wavs/0.wav"), "not wanted").unwrap();
        let archive = dir.join("model.tar.bz2");
        let made = Command::new("tar")
            .arg("-cjf")
            .arg(&archive)
            .arg("-C")
            .arg(dir.join("src"))
            .arg("model-v1")
            .status()
            .unwrap();
        assert!(made.success());
        let target = dir.join("models/model");
        let url = format!("file://{}", archive.display());
        let mut download = Download::start_archive(
            "Model",
            "The model",
            &url,
            &target,
            &["encoder.onnx", "tokens.txt"],
        )
        .unwrap();
        wait(&mut download).unwrap();
        assert_eq!(
            std::fs::read_to_string(target.join("encoder.onnx")).unwrap(),
            "encoder"
        );
        assert!(target.join("tokens.txt").is_file());
        assert!(!target.join("test_wavs").exists());
        assert!(!part_of(&target).exists());

        // A file the archive doesn't have fails it, and leaves nothing.
        let other = dir.join("models/other");
        let mut download =
            Download::start_archive("Model", "The model", &url, &other, &["missing.onnx"]).unwrap();
        let error = wait(&mut download).unwrap_err();
        assert!(
            error.starts_with("The model could not be downloaded"),
            "{error}"
        );
        assert!(!other.exists() && !part_of(&other).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn part_files_sit_beside_their_targets() {
        assert_eq!(
            part_of(Path::new("/v/en_US-amy-medium.onnx.json")),
            PathBuf::from("/v/en_US-amy-medium.onnx.json.part")
        );
    }
}
