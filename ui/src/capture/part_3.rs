#![allow(unused_imports)]
use super::*;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command as AsyncCommand;

impl VoiceRecorder {
    pub fn start() -> Result<Self, String> {
        let media_dir = ensure_media_temp_dir()?;
        let path = create_private_media_file(&media_dir, VOICE_FILE_PREFIX, "wav")?;
        let path_str = path.to_string_lossy().to_string();

        // Prefer pw-record; fall back to arecord if unavailable
        let child = match Command::new("pw-record")
            .args(["--format", "s16", "--rate", "16000", "--channels", "1", &path_str])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .or_else(|_| {
                Command::new("arecord")
                    .args(["-f", "S16_LE", "-r", "16000", "-c", "1", "-t", "wav", &path_str])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
            }) {
            Ok(child) => child,
            Err(e) => {
                let _ = fs::remove_file(&path);
                return Err(format!("Failed to start microphone recording (check pw-record/arecord): {e}"));
            }
        };

        Ok(Self {
            child,
            path,
            keep_file: false,
        })
    }
    /// Sends SIGINT to the recording process to finalize the WAV header and returns the file path.
    pub fn stop(mut self) -> Result<PathBuf, String> {
        let already_exited = matches!(self.child.try_wait(), Ok(Some(_)));
        if !already_exited {
            let pid = self.child.id().to_string();
            let _ = Command::new("kill")
                .args(["-INT", &pid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();

            let mut exited = false;
            for _ in 0..40 {
                if let Ok(Some(_)) = self.child.try_wait() {
                    exited = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if !exited {
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }

        let meta =
            fs::metadata(&self.path).map_err(|e| format!("Failed to read recording file: {e}"))?;
        if meta.len() <= 44 {
            let _ = fs::remove_file(&self.path);
            return Err("Recorded audio is too short".into());
        }
        enforce_file_mode_0600(&self.path);
        self.keep_file = true;
        Ok(self.path.clone())
    }
}

impl Drop for VoiceRecorder {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if !self.keep_file {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(super) fn sniff_image_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "image/gif"
    } else if bytes.starts_with(b"BM") {
        "image/bmp"
    } else {
        "image/png"
    }
}

/// Copies image bytes to the system clipboard (Wayland `wl-copy` / X11 `xclip`).
pub async fn copy_image_bytes_to_clipboard(bytes: Vec<u8>) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("Image data to copy to clipboard is empty".into());
    }
    let mime = sniff_image_mime(&bytes);
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        use std::io::Write;
        let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        let candidates: Vec<(&str, Vec<&str>)> = if is_wayland {
            vec![
                ("wl-copy", vec!["--type", mime]),
                ("xclip", vec!["-selection", "clipboard", "-t", mime]),
            ]
        } else {
            vec![
                ("xclip", vec!["-selection", "clipboard", "-t", mime]),
                ("wl-copy", vec!["--type", mime]),
            ]
        };

        let mut last_err = String::from("No clipboard copy tool found (wl-copy/xclip)");
        for (bin, args) in candidates {
            match Command::new(bin)
                .args(&args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
            {
                Ok(mut child) => {
                    if let Some(mut stdin) = child.stdin.take() {
                        if let Err(e) = stdin.write_all(&bytes) {
                            last_err = format!("Failed to write stdin to {bin}: {e}");
                            let _ = child.kill();
                            let _ = child.wait();
                            continue;
                        }
                        drop(stdin);
                    }
                    // wl-copy / xclip either forks into the background or exits immediately.
                    let deadline = std::time::Instant::now() + Duration::from_secs(2);
                    loop {
                        match child.try_wait() {
                            Ok(Some(status)) if status.success() => return Ok(()),
                            Ok(Some(status)) => {
                                last_err = format!("{bin} exited with status {status}");
                                break;
                            }
                            Ok(None) => {
                                if std::time::Instant::now() >= deadline {
                                    // Still running in the background holding clipboard ownership
                                    return Ok(());
                                }
                                std::thread::sleep(Duration::from_millis(25));
                            }
                            Err(e) => {
                                last_err = format!("Failed to check {bin} status: {e}");
                                break;
                            }
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => last_err = format!("Failed to run {bin}: {e}"),
            }
        }
        Err(last_err)
    })
    .await
    .map_err(|e| format!("Clipboard copy task failed: {e}"))?
}

pub(super) fn sanitize_download_filename(name: &str) -> String {
    let base = Path::new(name.trim())
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("attachment");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || c == '/' || c == '\\' || c == '\0' {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "attachment".to_string()
    } else {
        trimmed.to_string()
    }
}

pub(super) fn resolve_downloads_dir() -> PathBuf {
    if let Ok(out) = Command::new("xdg-user-dir").arg("DOWNLOAD").output()
        && out.status.success()
    {
        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !p.is_empty() {
            let pb = PathBuf::from(p);
            if pb.is_dir() {
                return pb;
            }
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    for candidate in ["Загрузки", "Downloads"] {
        let p = home.join(candidate);
        if p.is_dir() {
            return p;
        }
    }
    home.join("Downloads")
}

pub(super) fn unique_path_in_dir(dir: &Path, filename: &str) -> PathBuf {
    let clean = sanitize_download_filename(filename);
    let candidate = dir.join(&clean);
    if !candidate.exists() {
        return candidate;
    }
    let stem = Path::new(&clean)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("attachment");
    let ext = Path::new(&clean)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    for idx in 1..1000 {
        let next_name = if ext.is_empty() {
            format!("{stem} ({idx})")
        } else {
            format!("{stem} ({idx}).{ext}")
        };
        let p = dir.join(next_name);
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{}-{clean}", timestamp_ms()))
}

/// Writes model attachment bytes to a temporary directory and opens them with the default app (xdg-open) instead of saving to Downloads.
pub fn open_bytes_in_temp_viewer(filename: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.is_empty() {
        return Err("File data to open is empty".into());
    }
    let preview_dir = ensure_media_temp_dir()?.join("preview");
    fs::create_dir_all(&preview_dir)
        .map_err(|e| format!("Failed to create temporary preview directory: {e}"))?;
    let clean = sanitize_download_filename(filename);
    let seq = MEDIA_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = preview_dir.join(format!("{seq}-{clean}"));
    fs::write(&path, bytes).map_err(|e| format!("Failed to write temporary file: {e}"))?;
    enforce_file_mode_0600(&path);
    Command::new("xdg-open")
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to launch default viewer (xdg-open): {e}"))?;
    Ok(path)
}

/// Saves model attachment bytes to the user's Downloads folder.
pub fn save_bytes_to_downloads(filename: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.is_empty() {
        return Err("File data to save is empty".into());
    }
    let dir = resolve_downloads_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create Downloads directory: {e}"))?;
    let path = unique_path_in_dir(&dir, filename);
    fs::write(&path, bytes).map_err(|e| format!("Failed to save file to Downloads: {e}"))?;
    Ok(path)
}

