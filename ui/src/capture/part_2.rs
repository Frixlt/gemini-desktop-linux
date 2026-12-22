#![allow(unused_imports)]
use super::*;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command as AsyncCommand;


/// Captures a screen region, full screen, or active window and returns the temporary PNG path.
/// Supports both Wayland (`slurp+grim`, `hyprshot`, `spectacle`, `flameshot`, `gnome-screenshot`)
/// and X11 (`flameshot`, `maim`, `scrot`, `import`, `spectacle`, `gnome-screenshot`).
pub async fn capture_screen_mode(mode: ScreenshotMode) -> Result<PathBuf, String> {
    let media_dir = ensure_media_temp_dir()?;
    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();

    match mode {
        ScreenshotMode::Area => {
            if is_wayland {
                // 1. wlroots compositors (Hyprland/Sway): slurp + grim
                if let Ok(sel) = AsyncCommand::new("slurp")
                    .kill_on_drop(true)
                    .output()
                    .await
                {
                    if !sel.status.success() {
                        return Err("Screen capture was canceled".into());
                    }
                    let geom = String::from_utf8_lossy(&sel.stdout).trim().to_string();
                    if geom.is_empty() {
                        return Err("No screen region selected".into());
                    }
                    let out_path = create_private_media_file(&media_dir, SCREEN_FILE_PREFIX, "png")?;
                    let out_str = out_path.to_string_lossy().to_string();
                    if let Some(res) = try_capture_to_file("grim", &["-g", &geom, &out_str], &out_path).await {
                        return res;
                    }
                }
                // 2. hyprshot (Hyprland)
                if let Some(res) = try_capture_stdout_png("hyprshot", &["-m", "region", "-r", "-s"], &media_dir).await {
                    return res;
                }
                // 3. KDE Spectacle (Wayland)
                let spec_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
                let spec_str = spec_path.to_string_lossy().to_string();
                if let Some(res) = try_capture_to_file("spectacle", &["-b", "-n", "-r", "-o", &spec_str], &spec_path).await {
                    return res;
                }
                // 4. Flameshot (Wayland)
                if let Some(res) = try_capture_stdout_png("flameshot", &["gui", "--raw"], &media_dir).await {
                    return res;
                }
                // 5. GNOME Screenshot (Wayland)
                let gnome_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
                let gnome_str = gnome_path.to_string_lossy().to_string();
                if let Some(res) = try_capture_to_file("gnome-screenshot", &["-a", "-f", &gnome_str], &gnome_path).await {
                    return res;
                }
                // 6. Fall back to full-screen grim when slurp is not installed
                let grim_path = create_private_media_file(&media_dir, SCREEN_FILE_PREFIX, "png")?;
                let grim_str = grim_path.to_string_lossy().to_string();
                if let Some(res) = try_capture_to_file("grim", &[&grim_str], &grim_path).await {
                    return res;
                }
            }

            // X11 region capture: flameshot -> maim -s -> scrot -s -> import (interactive) -> spectacle -> gnome-screenshot
            if let Some(res) = try_capture_stdout_png("flameshot", &["gui", "--raw"], &media_dir).await {
                return res;
            }
            let maim_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
            let maim_str = maim_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("maim", &["-s", &maim_str], &maim_path).await {
                return res;
            }
            let scrot_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
            let scrot_str = scrot_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("scrot", &["-s", &scrot_str], &scrot_path).await {
                return res;
            }
            let import_path = create_private_media_file(&media_dir, SCREEN_FILE_PREFIX, "png")?;
            let import_str = import_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("import", &[&import_str], &import_path).await {
                return res;
            }
            let spec_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
            let spec_str = spec_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("spectacle", &["-b", "-n", "-r", "-o", &spec_str], &spec_path).await {
                return res;
            }
            let gnome_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
            let gnome_str = gnome_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("gnome-screenshot", &["-a", "-f", &gnome_str], &gnome_path).await {
                return res;
            }
        }
        ScreenshotMode::FullScreen => {
            if is_wayland {
                let grim_path = create_private_media_file(&media_dir, SCREEN_FILE_PREFIX, "png")?;
                let grim_str = grim_path.to_string_lossy().to_string();
                if let Some(res) = try_capture_to_file("grim", &[&grim_str], &grim_path).await {
                    return res;
                }
                let spec_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
                let spec_str = spec_path.to_string_lossy().to_string();
                if let Some(res) = try_capture_to_file("spectacle", &["-b", "-n", "-f", "-o", &spec_str], &spec_path).await {
                    return res;
                }
                let gnome_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
                let gnome_str = gnome_path.to_string_lossy().to_string();
                if let Some(res) = try_capture_to_file("gnome-screenshot", &["-f", &gnome_str], &gnome_path).await {
                    return res;
                }
                if let Some(res) = try_capture_stdout_png("flameshot", &["full", "--raw"], &media_dir).await {
                    return res;
                }
            }

            let import_path = create_private_media_file(&media_dir, SCREEN_FILE_PREFIX, "png")?;
            let import_str = import_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("import", &["-window", "root", &import_str], &import_path).await {
                return res;
            }
            let scrot_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
            let scrot_str = scrot_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("scrot", &[&scrot_str], &scrot_path).await {
                return res;
            }
            let maim_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
            let maim_str = maim_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("maim", &[&maim_str], &maim_path).await {
                return res;
            }
            let spec_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
            let spec_str = spec_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("spectacle", &["-b", "-n", "-f", "-o", &spec_str], &spec_path).await {
                return res;
            }
            let gnome_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
            let gnome_str = gnome_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("gnome-screenshot", &["-f", &gnome_str], &gnome_path).await {
                return res;
            }
        }
        ScreenshotMode::Window => {
            if is_wayland {
                if let Some(res) = try_capture_stdout_png("hyprshot", &["-m", "window", "-r", "-s"], &media_dir).await {
                    return res;
                }
                let spec_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
                let spec_str = spec_path.to_string_lossy().to_string();
                if let Some(res) = try_capture_to_file("spectacle", &["-b", "-n", "-a", "-o", &spec_str], &spec_path).await {
                    return res;
                }
                let gnome_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
                let gnome_str = gnome_path.to_string_lossy().to_string();
                if let Some(res) = try_capture_to_file("gnome-screenshot", &["-w", "-f", &gnome_str], &gnome_path).await {
                    return res;
                }
                // On wlroots etc., gracefully fall back to region capture when no dedicated window tool is available
                return Box::pin(capture_screen_mode(ScreenshotMode::Area)).await;
            }

            let scrot_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
            let scrot_str = scrot_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("scrot", &["-u", &scrot_str], &scrot_path).await {
                return res;
            }
            let spec_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
            let spec_str = spec_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("spectacle", &["-b", "-n", "-a", "-o", &spec_str], &spec_path).await {
                return res;
            }
            let gnome_path = next_media_file_path(&media_dir, SCREEN_FILE_PREFIX, "png");
            let gnome_str = gnome_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("gnome-screenshot", &["-w", "-f", &gnome_str], &gnome_path).await {
                return res;
            }
            let import_path = create_private_media_file(&media_dir, SCREEN_FILE_PREFIX, "png")?;
            let import_str = import_path.to_string_lossy().to_string();
            if let Some(res) = try_capture_to_file("import", &[&import_str], &import_path).await {
                return res;
            }
        }
    }

    if let Some(res) = try_capture_portal(mode, &media_dir).await {
        return res;
    }

    Err(if is_wayland {
        "No screen capture tool found (grim/slurp, hyprshot, spectacle, flameshot, portal)".into()
    } else {
        "No screen capture tool found (flameshot, maim, scrot, import, portal)".into()
    })
}
/// Default region screen capture (backward-compatible wrapper).
#[allow(dead_code)]
pub async fn capture_screen() -> Result<PathBuf, String> {
    capture_screen_mode(ScreenshotMode::Area).await
}
/// Selects a supported image MIME type from clipboard targets by priority.
pub(super) fn select_clipboard_image_mime(targets: &str) -> Option<(&'static str, &'static str)> {
    pub(super) const SUPPORTED: [(&str, &str); 8] = [
        ("image/png", "png"),
        ("image/jpeg", "jpg"),
        ("image/jpg", "jpg"),
        ("image/webp", "webp"),
        ("image/gif", "gif"),
        ("image/bmp", "bmp"),
        ("image/x-bmp", "bmp"),
        ("image/x-ms-bmp", "bmp"),
    ];
    let offered: Vec<String> = targets
        .lines()
        .map(|line| {
            line.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect();
    for (mime, ext) in SUPPORTED {
        if offered.iter().any(|t| t == mime) {
            return Some((mime, ext));
        }
    }
    None
}
pub(super) fn select_clipboard_file_uri_mime(targets: &str) -> Option<&'static str> {
    pub(super) const URI_MIMES: [&str; 2] = ["text/uri-list", "x-special/gnome-copied-files"];
    let offered: Vec<String> = targets
        .lines()
        .map(|line| {
            line.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect();
    URI_MIMES
        .into_iter()
        .find(|&mime| offered.iter().any(|t| t == mime))
}
pub(super) fn percent_decode_uri_path(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
/// Extracts real file paths from `text/uri-list` / `x-special/gnome-copied-files` clipboard payloads.
pub fn parse_clipboard_file_uris(raw: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.eq_ignore_ascii_case("copy")
            || trimmed.eq_ignore_ascii_case("cut")
        {
            continue;
        }
        let rest = if let Some(r) = trimmed.strip_prefix("file://localhost/") {
            format!("/{r}")
        } else if let Some(r) = trimmed.strip_prefix("file://") {
            r.to_string()
        } else {
            continue;
        };
        let without_query = rest.split(['?', '#']).next().unwrap_or(&rest);
        let decoded = percent_decode_uri_path(without_query).unwrap_or_else(|| without_query.to_string());
        if decoded.is_empty() || decoded.contains('\0') {
            continue;
        }
        let p = PathBuf::from(decoded);
        if p.is_file() && !paths.contains(&p) {
            paths.push(p);
        }
    }
    paths
}

pub(super) fn sniff_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.starts_with(b"BM") {
        Some("bmp")
    } else {
        None
    }
}

pub(super) fn write_clipboard_image_bytes(dir: &Path, ext: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.is_empty() {
        return Err("Clipboard image data is empty".into());
    }
    if bytes.len() > MAX_CLIPBOARD_IMAGE_BYTES {
        return Err("Clipboard image is too large (max 50MB)".into());
    }
    let real_ext = sniff_image_ext(bytes).unwrap_or(ext);
    let out_path = create_private_media_file(dir, CLIPBOARD_FILE_PREFIX, real_ext)?;
    if let Err(e) = fs::write(&out_path, bytes) {
        let _ = fs::remove_file(&out_path);
        return Err(format!("Failed to save clipboard image: {e}"));
    }
    enforce_file_mode_0600(&out_path);
    Ok(out_path)
}

pub(super) async fn run_clipboard_command_timeout(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<std::process::Output, String> {
    let mut cmd = AsyncCommand::new(program);
    cmd.args(args).kill_on_drop(true);
    match tokio::time::timeout(timeout, cmd.output()).await {
        Ok(Ok(output)) => Ok(output),
        Ok(Err(e)) => Err(format!("failed to run {program}: {e}")),
        Err(_) => Err(format!("{program} timed out")),
    }
}

pub(super) async fn run_clipboard_command(
    program: &str,
    args: &[&str],
) -> Result<std::process::Output, String> {
    run_clipboard_command_timeout(program, args, CLIPBOARD_CMD_TIMEOUT).await
}

/// Returns file paths if the system clipboard contains an image or copied files (`text/uri-list`).
/// Uses `wl-paste` on Wayland and `xclip` on X11.
pub async fn read_clipboard_media() -> Result<Vec<PathBuf>, String> {
    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let is_x11 = std::env::var_os("DISPLAY").is_some();
    let transfer_timeout = Duration::from_secs(10);
    if is_wayland
        && let Ok(list_out) = run_clipboard_command("wl-paste", &["--list-types"]).await
        && list_out.status.success()
    {
        let types = String::from_utf8_lossy(&list_out.stdout);
        if let Some((mime, ext)) = select_clipboard_image_mime(&types) {
            let img_out =
                run_clipboard_command_timeout("wl-paste", &["--type", mime], transfer_timeout)
                    .await?;
            if !img_out.status.success() {
                let err = String::from_utf8_lossy(&img_out.stderr);
                return Err(format!("failed to read clipboard image: {}", err.trim()));
            }
            let media_dir = ensure_media_temp_dir()?;
            let path = write_clipboard_image_bytes(&media_dir, ext, &img_out.stdout)?;
            return Ok(vec![path]);
        }
        if let Some(uri_mime) = select_clipboard_file_uri_mime(&types)
            && let Ok(uri_out) =
                run_clipboard_command("wl-paste", &["--no-newline", "--type", uri_mime]).await
            && uri_out.status.success()
        {
            let paths = parse_clipboard_file_uris(&String::from_utf8_lossy(&uri_out.stdout));
            if !paths.is_empty() {
                return Ok(paths);
            }
        }
        if !is_x11 {
            return Ok(Vec::new());
        }
    }
    if is_x11
        && let Ok(list_out) =
            run_clipboard_command("xclip", &["-selection", "clipboard", "-t", "TARGETS", "-o"])
                .await
        && list_out.status.success()
    {
        let types = String::from_utf8_lossy(&list_out.stdout);
        if let Some((mime, ext)) = select_clipboard_image_mime(&types) {
            let img_out = run_clipboard_command_timeout(
                "xclip",
                &["-selection", "clipboard", "-t", mime, "-o"],
                transfer_timeout,
            )
            .await?;
            if !img_out.status.success() {
                let err = String::from_utf8_lossy(&img_out.stderr);
                return Err(format!("failed to read clipboard image: {}", err.trim()));
            }
            let media_dir = ensure_media_temp_dir()?;
            let path = write_clipboard_image_bytes(&media_dir, ext, &img_out.stdout)?;
            return Ok(vec![path]);
        }
        if let Some(uri_mime) = select_clipboard_file_uri_mime(&types)
            && let Ok(uri_out) =
                run_clipboard_command("xclip", &["-selection", "clipboard", "-t", uri_mime, "-o"])
                    .await
            && uri_out.status.success()
        {
            let paths = parse_clipboard_file_uris(&String::from_utf8_lossy(&uri_out.stdout));
            if !paths.is_empty() {
                return Ok(paths);
            }
        }
    }
    Ok(Vec::new())
}

/// Saves any image from the system clipboard to the dedicated temp directory and returns its path.
#[allow(dead_code)]
pub async fn read_clipboard_image() -> Result<Option<PathBuf>, String> {
    Ok(read_clipboard_media().await?.into_iter().next())
}

/// Real-time voice recording session using PipeWire (`pw-record`) or ALSA (`arecord`).
pub struct VoiceRecorder {
    pub(super) child: Child,
    pub(super) path: PathBuf,
    pub(super) keep_file: bool,
}
