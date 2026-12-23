#![allow(unused_imports)]
use super::*;
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::stream;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;


pub(super) async fn read_body_bytes(
    chunked: bool,
    content_len: Option<usize>,
    reader: &mut BufReader<UnixStream>,
) -> Result<Vec<u8>, String> {
    if chunked {
        let mut out = Vec::new();
        loop {
            let mut size_line = String::new();
            let n = reader
                .read_line(&mut size_line)
                .await
                .map_err(|e| format!("Failed to read chunk size: {e}"))?;
            if n == 0 {
                break;
            }
            let hex = size_line.trim().split(';').next().unwrap_or("0");
            let sz = usize::from_str_radix(hex, 16)
                .map_err(|e| format!("Invalid chunk size ({hex}): {e}"))?;
            if sz == 0 {
                let mut trail = String::new();
                let _ = reader.read_line(&mut trail).await;
                break;
            }
            if sz > MAX_HTTP_BODY_BYTES || out.len().saturating_add(sz) > MAX_HTTP_BODY_BYTES {
                return Err(format!("response body exceeds max size ({MAX_HTTP_BODY_BYTES}B)"));
            }
            let mut buf = vec![0u8; sz];
            reader
                .read_exact(&mut buf)
                .await
                .map_err(|e| format!("failed to read chunk body: {e}"))?;
            out.extend_from_slice(&buf);
            let mut crlf = [0u8; 2];
            reader
                .read_exact(&mut crlf)
                .await
                .map_err(|e| format!("failed to read chunk CRLF: {e}"))?;
        }
        Ok(out)
    } else if let Some(len) = content_len {
        if len > MAX_HTTP_BODY_BYTES {
            return Err(format!("response body exceeds max size ({MAX_HTTP_BODY_BYTES}B)"));
        }
        let mut buf = vec![0u8; len];
        reader
            .read_exact(&mut buf)
            .await
            .map_err(|e| format!("failed to read response body: {e}"))?;
        Ok(buf)
    } else {
        let mut out = Vec::new();
        let mut limited = reader.take((MAX_HTTP_BODY_BYTES + 1) as u64);
        limited
            .read_to_end(&mut out)
            .await
            .map_err(|e| format!("failed to read response body EOF: {e}"))?;
        if out.len() > MAX_HTTP_BODY_BYTES {
            return Err(format!("response body exceeds max size ({MAX_HTTP_BODY_BYTES}B)"));
        }
        Ok(out)
    }
}
pub(super) fn format_http_error(status: u16, body: &[u8]) -> String {
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(body)
        && let Some(err) = v.get("error").and_then(|e| e.as_str())
    {
        let trimmed = err.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let text = String::from_utf8_lossy(body);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {trimmed}")
    }
}
pub(super) async fn request_bytes_with_timeout(
    method: &str,
    path: &str,
    body: Option<&[u8]>,
    timeout_secs: u64,
) -> Result<Vec<u8>, String> {
    tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), async {
        let (status, chunked, content_len, mut reader) =
            send_http_request(method, path, body).await?;
        let bytes = read_body_bytes(chunked, content_len, &mut reader).await?;
        if status >= 400 {
            return Err(format_http_error(status, &bytes));
        }
        Ok(bytes)
    })
    .await
    .map_err(|_| format!("IPC request timed out ({method} {path})"))?
}
pub(super) async fn request_bytes(method: &str, path: &str, body: Option<&[u8]>) -> Result<Vec<u8>, String> {
    request_bytes_with_timeout(method, path, body, IPC_REQUEST_TIMEOUT.as_secs()).await
}
pub(crate) async fn request_json<T: for<'de> Deserialize<'de>>(
    method: &str,
    path: &str,
    body: Option<&[u8]>,
) -> Result<T, String> {
    let bytes = request_bytes(method, path, body).await?;
    serde_json::from_slice(&bytes).map_err(|e| format!("Failed to parse JSON: {e}"))
}
pub async fn health() -> Result<HealthResponse, String> {
    request_json("GET", "/health", None).await
}
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ProxyConfigResponse {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub no_proxy: String,
    #[serde(default)]
    pub env_proxy: String,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProxyTestResponse {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub status_code: i32,
    #[serde(default)]
    pub latency_ms: i64,
    #[serde(default)]
    pub error: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DetectedBrowser {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub binary: String,
    #[serde(default)]
    pub installed: bool,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BrowserSettingsResponse {
    #[serde(default)]
    pub preferred_browser: String,
    #[serde(default)]
    pub permission: String,
    #[serde(default)]
    pub detected_browsers: Vec<DetectedBrowser>,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AccountProfileInfo {
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub logged_in: bool,
    #[serde(default)]
    #[allow(dead_code)]
    pub daemon_running: bool,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub socket_path: String,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AccountsListResponse {
    #[serde(default)]
    #[allow(dead_code)]
    pub active_profile: String,
    #[serde(default)]
    pub accounts: Vec<AccountProfileInfo>,
}
pub async fn get_profile() -> Result<UserProfile, String> {
    request_json("GET", "/v1/profile", None).await
}
pub async fn get_avatar_bytes() -> Result<Vec<u8>, String> {
    request_bytes("GET", "/v1/profile/avatar", None).await
}
pub async fn get_proxy() -> Result<ProxyConfigResponse, String> {
    request_json("GET", "/v1/proxy", None).await
}
pub async fn patch_proxy(
    enabled: bool,
    url: String,
    no_proxy: String,
) -> Result<ProxyConfigResponse, String> {
    let body = serde_json::to_vec(&serde_json::json!({
        "enabled": enabled,
        "url": url,
        "no_proxy": no_proxy,
    }))
    .map_err(|e| e.to_string())?;
    request_json("PATCH", "/v1/proxy", Some(&body)).await
}
pub async fn test_proxy(
    enabled: bool,
    url: String,
    no_proxy: String,
) -> Result<ProxyTestResponse, String> {
    let body = serde_json::to_vec(&serde_json::json!({
        "enabled": enabled,
        "url": url,
        "no_proxy": no_proxy,
    }))
    .map_err(|e| e.to_string())?;
    request_json("POST", "/v1/proxy/test", Some(&body)).await
}
#[allow(dead_code)]
pub async fn get_browser_settings() -> Result<BrowserSettingsResponse, String> {
    request_json("GET", "/v1/browser", None).await
}
#[allow(dead_code)]
pub async fn patch_browser_settings(
    preferred_browser: String,
    permission: String,
) -> Result<BrowserSettingsResponse, String> {
    let body = serde_json::to_vec(&serde_json::json!({
        "preferred_browser": preferred_browser,
        "permission": permission,
    }))
    .map_err(|e| e.to_string())?;
    request_json("PATCH", "/v1/browser", Some(&body)).await
}
pub async fn list_accounts() -> Result<AccountsListResponse, String> {
    request_json("GET", "/v1/accounts", None).await
}
pub async fn ensure_account_daemon(profile: String) -> Result<AccountProfileInfo, String> {
    let body = serde_json::to_vec(&serde_json::json!({ "profile": profile }))
        .map_err(|e| e.to_string())?;
    request_json("POST", "/v1/accounts/ensure", Some(&body)).await
}
pub async fn login_account(profile: String) -> Result<AccountProfileInfo, String> {
    let body = serde_json::to_vec(&serde_json::json!({ "profile": profile }))
        .map_err(|e| e.to_string())?;
    // OAuth login in browser can take up to 3 minutes
    let bytes = request_bytes_with_timeout("POST", "/v1/accounts/login", Some(&body), 190).await?;
    serde_json::from_slice(&bytes).map_err(|e| format!("Failed to parse JSON: {e}"))
}
pub(super) fn strip_deleted_exe_suffix(path: std::path::PathBuf) -> std::path::PathBuf {
    if let Some(s) = path.to_str()
        && let Some(stripped) = s.strip_suffix(" (deleted)")
    {
        return std::path::PathBuf::from(stripped);
    }
    path
}
pub(super) fn resolve_ui_executable() -> std::path::PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        let cleaned = strip_deleted_exe_suffix(exe);
        if cleaned.is_file() {
            return cleaned;
        }
    }
    if let Some(arg0) = std::env::args_os().next() {
        let p = std::path::PathBuf::from(arg0);
        if p.is_file() {
            return p;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let local_bin = std::path::PathBuf::from(home).join(".local/bin/gemini-ui");
        if local_bin.is_file() {
            return local_bin;
        }
    }
    std::path::PathBuf::from("gemini-ui")
}
/// Opens an additional independent `gemini-ui` window for the currently active account profile,
/// optionally jumping straight into a specific conversation ID.
pub fn spawn_new_window_current_profile(conv_id: Option<&str>) -> Result<(), String> {
    let exe = resolve_ui_executable();
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("--new-window");
    if let Some(p) = active_profile() {
        cmd.arg("--profile").arg(p);
    }
    if let Some(cid) = conv_id.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.arg("--conv").arg(cid);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open new window ({}): {e}", exe.display()))
}
/// Opens a separate `gemini-ui` window for the given profile ("default" or custom name).
pub fn spawn_ui_window_for_profile(profile: &str) -> Result<(), String> {
    let exe = resolve_ui_executable();
    let mut cmd = std::process::Command::new(&exe);
    let norm = normalize_profile(profile)?;
    // Always pass --new-window so clicking "Open in new window" unconditionally spawns
    // a fresh window instead of silently hitting D-Bus single-instance activation.
    cmd.arg("--new-window");
    cmd.env_remove("GEMINI_REMOTE_PROFILE");
    match norm {
        Some(p) => {
            cmd.arg("--profile").arg(p);
        }
        None => {
            cmd.arg("--profile").arg("default");
        }
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open new window ({}): {e}", exe.display()))
}
pub async fn list_models() -> Result<ModelsResponse, String> {
    request_json("GET", "/v1/models", None).await
}
pub async fn list_bots() -> Result<BotsResponse, String> {
    request_json("GET", "/v1/bots", None).await
}
pub async fn list_devices() -> Result<DevicesResponse, String> {
    request_json("GET", "/v1/devices", None).await
}
pub async fn get_remote_status() -> Result<RemoteStatusSnapshot, String> {
    request_json("GET", "/v1/remote/status", None).await
}
pub async fn toggle_remote(enabled: bool) -> Result<RemoteStatusSnapshot, String> {
    let body = serde_json::to_vec(&serde_json::json!({ "enabled": enabled }))
        .map_err(|e| e.to_string())?;
    request_json("POST", "/v1/remote/toggle", Some(&body)).await
}
pub async fn patch_computer_use(patch: serde_json::Value) -> Result<Box<ComputerUseState>, String> {
    let body = serde_json::to_vec(&patch).map_err(|e| e.to_string())?;
    request_json("PATCH", "/v1/computer-use", Some(&body)).await
}
/// Save a computer-use key at `path` (live-key, chrome-key). Empty string deletes it.
pub async fn set_computer_use_key(path: &'static str, key: String) -> Result<Box<ComputerUseState>, String> {
    if key.is_empty() {
        return request_json("DELETE", path, None).await;
    }
    let body = serde_json::to_vec(&serde_json::json!({ "key": key })).map_err(|e| e.to_string())?;
    request_json("PUT", path, Some(&body)).await
}
pub async fn list_computer_use_apps() -> Result<Vec<ComputerUseApp>, String> {
    #[derive(Deserialize)]
    struct Apps {
        apps: Vec<ComputerUseApp>,
    }
    let res: Apps = request_json("GET", "/v1/computer-use/apps", None).await?;
    Ok(res.apps)
}
pub async fn answer_computer_use(
    id: String,
    decision: &'static str,
) -> Result<Box<ComputerUseState>, String> {
    let body = serde_json::to_vec(&serde_json::json!({ "id": id, "decision": decision }))
        .map_err(|e| e.to_string())?;
    request_json("POST", "/v1/computer-use/consent", Some(&body)).await
}
pub async fn control_computer_use(action: &'static str) -> Result<Box<ComputerUseState>, String> {
    let body = serde_json::to_vec(&serde_json::json!({ "action": action }))
        .map_err(|e| e.to_string())?;
    request_json("POST", "/v1/computer-use/control", Some(&body)).await
}
pub async fn register_remote() -> Result<RemoteStatusSnapshot, String> {
    request_json("POST", "/v1/remote/register", Some(b"{}")).await
}
pub async fn add_remote_folder(path: String) -> Result<RemoteStatusSnapshot, String> {
    let body = serde_json::to_vec(&serde_json::json!({ "path": path }))
        .map_err(|e| e.to_string())?;
    request_json("POST", "/v1/remote/folders", Some(&body)).await
}
pub async fn remove_remote_folder(path: String) -> Result<RemoteStatusSnapshot, String> {
    let body = serde_json::to_vec(&serde_json::json!({ "path": path }))
        .map_err(|e| e.to_string())?;
    request_json("DELETE", "/v1/remote/folders", Some(&body)).await
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TosSection {
    #[serde(default)]
    pub heading: String,
    #[serde(default)]
    pub paragraphs: Vec<String>,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TosData {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub title_paragraph: String,
    #[serde(default)]
    pub sections: Vec<TosSection>,
    #[serde(default)]
    pub short_form_tos_text: String,
    #[serde(default)]
    pub robin_privacy_url: String,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TermsOfServiceResponse {
    #[serde(default)]
    pub tos_version: i32,
    #[serde(default)]
    pub tos_version_no: i64,
    #[serde(default)]
    pub tos_data: Option<TosData>,
}
#[derive(Debug, Serialize)]
pub(super) struct AcceptTosRequest {
    pub(super) tos_version: i32,
    pub(super) tos_version_no: i64,
}
/// Returns true when an API/gRPC error indicates macOS RobinService status=9
/// (FAILED_PRECONDITION: Terms of Service must be accepted before proceeding).
pub fn is_tos_required_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("before proceeding, please accept our terms of service")
        || lower.contains("tos_out_of_date")
        || (lower.contains("status=9") && lower.contains("terms of service"))
}
/// Returns true when the active profile daemon has no saved OAuth token yet.
pub fn is_auth_required_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("no saved auth token") || lower.contains("no stored auth token")
        || lower.contains("token.json: no such file")
        || lower.contains("refresh_token")
        || lower.contains("gemini-remote login")
}
