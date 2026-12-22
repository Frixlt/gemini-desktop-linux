#![allow(unused_imports)]
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command as AsyncCommand;


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;
mod part_3;
#[allow(unused_imports)]
pub use part_3::*;
#[cfg(test)]
mod tests;

pub(super) const MEDIA_DIR_NAME: &str = "gemini-ui-media";
pub(super) const SCREEN_FILE_PREFIX: &str = "gemini-screen-";
pub(super) const VOICE_FILE_PREFIX: &str = "gemini-voice-";
pub(super) const CLIPBOARD_FILE_PREFIX: &str = "gemini-clipboard-";
pub(super) const STALE_MEDIA_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
pub(super) const CLIPBOARD_CMD_TIMEOUT: Duration = Duration::from_secs(3);
pub(super) const MAX_CLIPBOARD_IMAGE_BYTES: usize = 50 * 1024 * 1024;
pub(super) static MEDIA_FILE_SEQ: AtomicU64 = AtomicU64::new(1);
pub(super) fn timestamp_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}
#[cfg(unix)]
pub(crate) fn current_uid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    if let Ok(meta) = fs::metadata("/proc/self") {
        return meta.uid();
    }
    std::env::var("UID")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or_else(std::process::id)
}
#[cfg(not(unix))]
pub(crate) fn current_uid() -> u32 {
    std::process::id()
}
pub(super) fn resolve_media_temp_dir_from(
    runtime_dir: Option<&str>,
    cache_home: Option<&str>,
    home: Option<&str>,
    temp_dir: &Path,
    uid: u32,
) -> PathBuf {
    if let Some(dir) = runtime_dir.filter(|s| !s.is_empty()) {
        return PathBuf::from(dir).join(MEDIA_DIR_NAME);
    }
    if let Some(dir) = cache_home.filter(|s| !s.is_empty()) {
        return PathBuf::from(dir).join(MEDIA_DIR_NAME);
    }
    if let Some(dir) = home.filter(|s| !s.is_empty()) {
        return PathBuf::from(dir).join(".cache").join(MEDIA_DIR_NAME);
    }
    temp_dir
        .join(format!("gemini-ui-{uid}"))
        .join(MEDIA_DIR_NAME)
}
/// Returns the dedicated directory path for temporary screenshots and voice recordings created by this app.
pub fn media_temp_dir() -> PathBuf {
    let runtime_dir = std::env::var("XDG_RUNTIME_DIR").ok();
    let cache_home = std::env::var("XDG_CACHE_HOME").ok();
    let home = std::env::var("HOME").ok();
    resolve_media_temp_dir_from(
        runtime_dir.as_deref(),
        cache_home.as_deref(),
        home.as_deref(),
        &std::env::temp_dir(),
        current_uid(),
    )
}
pub(super) fn ensure_media_temp_dir_at(dir: &Path) -> Result<PathBuf, String> {
    if let Some(parent) = dir.parent()
        && parent
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("gemini-ui-"))
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create parent temp media directory: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let pmeta = fs::symlink_metadata(parent)
                .map_err(|e| format!("Failed to inspect parent temp media directory: {e}"))?;
            if pmeta.file_type().is_symlink() || !pmeta.is_dir() {
                return Err("Temp media parent path is not a safe directory".into());
            }
            if pmeta.uid() != current_uid() {
                return Err("Temp media parent directory is not owned by the current user".into());
            }
            fs::set_permissions(parent, fs::Permissions::from_mode(0o700))
                .map_err(|e| format!("Failed to set permissions on temp media parent directory: {e}"))?;
        }
    }

    fs::create_dir_all(dir).map_err(|e| format!("Failed to create temp media directory: {e}"))?;
    let meta =
        fs::symlink_metadata(dir).map_err(|e| format!("Failed to inspect temp media directory: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err("Temp media path is not a safe directory".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if meta.uid() != current_uid() {
            return Err("Temp media directory is not owned by the current user".into());
        }
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("Failed to set permissions on temp media directory: {e}"))?;
    }
    Ok(dir.to_path_buf())
}
pub(super) fn ensure_media_temp_dir() -> Result<PathBuf, String> {
    ensure_media_temp_dir_at(&media_temp_dir())
}
pub(super) fn enforce_file_mode_0600(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}
pub(super) fn next_media_file_path(dir: &Path, prefix: &str, ext: &str) -> PathBuf {
    let seq = MEDIA_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(
        "{prefix}{}-{}-{seq}.{ext}",
        std::process::id(),
        timestamp_ms()
    ))
}
pub(super) fn create_private_media_file(dir: &Path, prefix: &str, ext: &str) -> Result<PathBuf, String> {
    for _ in 0..8 {
        let path = next_media_file_path(dir, prefix, ext);
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&path) {
            Ok(_) => {
                enforce_file_mode_0600(&path);
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Failed to create temp media file: {e}")),
        }
    }
    Err("Failed to generate a unique temporary media file path".into())
}
pub(super) fn has_managed_media_prefix(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            name.starts_with(SCREEN_FILE_PREFIX)
                || name.starts_with(VOICE_FILE_PREFIX)
                || name.starts_with(CLIPBOARD_FILE_PREFIX)
        })
}
pub(super) fn is_managed_media_file_in(path: &Path, media_dir: &Path) -> bool {
    if !has_managed_media_prefix(path) {
        return false;
    }
    let Ok(lmeta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !lmeta.file_type().is_file() {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    let (Ok(canon_dir), Ok(canon_parent)) = (fs::canonicalize(media_dir), fs::canonicalize(parent))
    else {
        return false;
    };
    canon_parent == canon_dir
}
/// Safely checks whether a path is a regular file inside this app's dedicated temp media directory.
pub fn is_managed_media_file(path: &Path) -> bool {
    is_managed_media_file_in(path, &media_temp_dir())
}
pub(super) fn remove_managed_media_file_in(path: &Path, media_dir: &Path) -> bool {
    if !is_managed_media_file_in(path, media_dir) {
        return false;
    }
    fs::remove_file(path).is_ok()
}
/// Safely removes a file only if it belongs to this app's temp media directory.
/// Never deletes user-selected files from the file picker or symbolic links.
pub fn remove_managed_media_file(path: &Path) -> bool {
    remove_managed_media_file_in(path, &media_temp_dir())
}
pub(super) fn cleanup_stale_media_files_in(dir: &Path, max_age: Duration) -> usize {
    let Ok(dmeta) = fs::symlink_metadata(dir) else {
        return 0;
    };
    if dmeta.file_type().is_symlink() || !dmeta.is_dir() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if !has_managed_media_prefix(&path) {
            continue;
        }
        let Ok(lmeta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !lmeta.file_type().is_file() {
            continue;
        }
        let Ok(modified) = lmeta.modified() else {
            continue;
        };
        if now
            .duration_since(modified)
            .map(|age| age >= max_age)
            .unwrap_or(false)
            && fs::remove_file(&path).is_ok()
        {
            removed += 1;
        }
    }
    let preview_dir = dir.join("preview");
    if let Ok(pmeta) = fs::symlink_metadata(&preview_dir)
        && !pmeta.file_type().is_symlink()
        && pmeta.is_dir()
        && let Ok(pentries) = fs::read_dir(&preview_dir)
    {
        for entry in pentries.flatten() {
            let path = entry.path();
            let Ok(lmeta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !lmeta.file_type().is_file() {
                continue;
            }
            let Ok(modified) = lmeta.modified() else {
                continue;
            };
            if now
                .duration_since(modified)
                .map(|age| age >= max_age)
                .unwrap_or(false)
                && fs::remove_file(&path).is_ok()
            {
                removed += 1;
            }
        }
    }
    removed
}
/// On startup, removes stale temporary files older than 24 hours from the dedicated media directory.
pub fn cleanup_stale_media_files() -> usize {
    cleanup_stale_media_files_in(&media_temp_dir(), STALE_MEDIA_MAX_AGE)
}
/// Screenshot capture mode (region / full screen / active window).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenshotMode {
    Area,
    FullScreen,
    Window,
}
/// Checks whether a path is a screenshot or clipboard image generated by this app.
pub fn is_screenshot_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            name.starts_with(SCREEN_FILE_PREFIX) || name.starts_with(CLIPBOARD_FILE_PREFIX)
        })
}
/// Checks whether an attachment path is an image based on its file extension.
pub fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|ext| matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"))
}
pub(super) fn is_non_empty_file(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false)
}
pub(super) async fn try_capture_to_file(program: &str, args: &[&str], out_path: &Path) -> Option<Result<PathBuf, String>> {
    match tokio::time::timeout(
        Duration::from_secs(120),
        AsyncCommand::new(program)
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    {
        Err(_) => {
            let _ = fs::remove_file(out_path);
            Some(Err(format!("{program} screen capture timed out")))
        }
        Ok(Ok(out)) if out.status.success() && is_non_empty_file(out_path) => {
            enforce_file_mode_0600(out_path);
            Some(Ok(out_path.to_path_buf()))
        }
        Ok(Ok(out)) => {
            let _ = fs::remove_file(out_path);
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let low = err.to_ascii_lowercase();
            if low.contains("cancel") || low.contains("abort") {
                return Some(Err("Screen capture was canceled".into()));
            }
            None
        }
        Ok(Err(_)) => {
            let _ = fs::remove_file(out_path);
            None
        }
    }
}
pub(super) async fn try_capture_stdout_png(program: &str, args: &[&str], media_dir: &Path) -> Option<Result<PathBuf, String>> {
    match tokio::time::timeout(
        Duration::from_secs(10),
        AsyncCommand::new(program)
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    {
        Err(_) => Some(Err(format!("{program} screen capture timed out"))),
        Ok(Ok(out)) if out.status.success() && !out.stdout.is_empty() => {
            let out_path = match create_private_media_file(media_dir, SCREEN_FILE_PREFIX, "png") {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            if let Err(e) = fs::write(&out_path, &out.stdout) {
                let _ = fs::remove_file(&out_path);
                return Some(Err(format!("Failed to save screen capture: {e}")));
            }
            enforce_file_mode_0600(&out_path);
            Some(Ok(out_path))
        }
        Ok(Ok(out)) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let low = err.to_ascii_lowercase();
            if low.contains("cancel") || low.contains("abort") {
                return Some(Err("Screen capture was canceled".into()));
            }
            None
        }
        Ok(Err(_)) => None,
    }
}
/// Captures a screenshot via XDG Desktop Portal (`org.freedesktop.portal.Screenshot`).
pub(super) async fn try_capture_portal(mode: ScreenshotMode, media_dir: &Path) -> Option<Result<PathBuf, String>> {
    use iced::futures::StreamExt;
    use std::collections::HashMap;
    use zbus::zvariant::{ObjectPath, OwnedValue, Value};
    use zbus::{Connection, Proxy};

    let conn = Connection::session().await.ok()?;
    let unique = conn
        .unique_name()?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let token = format!("gemini_ui_shot_{}", std::process::id());
    let req_path = format!("/org/freedesktop/portal/desktop/request/{unique}/{token}");
    let obj_path = ObjectPath::try_from(req_path.as_str()).ok()?;

    let req_proxy = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        obj_path,
        "org.freedesktop.portal.Request",
    )
    .await
    .ok()?;
    let mut response_stream = req_proxy.receive_signal("Response").await.ok()?;

    let portal = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot",
    )
    .await
    .ok()?;

    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("interactive", Value::from(!matches!(mode, ScreenshotMode::FullScreen)));

    let _handle: zbus::zvariant::OwnedObjectPath = portal
        .call("Screenshot", &("", options))
        .await
        .ok()?;

    let signal = match tokio::time::timeout(Duration::from_secs(120), response_stream.next()).await {
        Ok(Some(sig)) => sig,
        Ok(None) => return Some(Err("Portal screenshot returned no response".into())),
        Err(_) => return Some(Err("Portal screenshot timed out".into())),
    };

    let (code, results): (u32, HashMap<String, OwnedValue>) = match signal.body().deserialize() {
        Ok(v) => v,
        Err(e) => return Some(Err(format!("Failed to parse portal screenshot response: {e}"))),
    };
    if code == 1 {
        return Some(Err("Screen capture was canceled".into()));
    }
    if code != 0 {
        return Some(Err(format!("Portal screenshot failed (code {code})")));
    }

    let uri_val = results.get("uri")?;
    let uri = <String>::try_from(uri_val.clone()).ok()?;
    let src_path = crate::filepicker::file_uri_to_path(&uri)?;
    let out_path = match create_private_media_file(media_dir, SCREEN_FILE_PREFIX, "png") {
        Ok(p) => p,
        Err(e) => return Some(Err(e)),
    };
    if let Err(e) = fs::copy(&src_path, &out_path) {
        let _ = fs::remove_file(&out_path);
        return Some(Err(format!("Failed to copy portal screenshot: {e}")));
    }
    enforce_file_mode_0600(&out_path);
    let _ = fs::remove_file(&src_path);
    Some(Ok(out_path))
}
