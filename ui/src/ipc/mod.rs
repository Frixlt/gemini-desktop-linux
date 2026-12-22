#![allow(unused_imports)]
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::stream;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;
mod part_3;
#[allow(unused_imports)]
pub use part_3::*;
mod part_4;
#[allow(unused_imports)]
pub use part_4::*;
mod part_5;
#[allow(unused_imports)]
pub use part_5::*;
mod part_6;
#[allow(unused_imports)]
pub use part_6::*;
mod part_7;
#[allow(unused_imports)]
pub use part_7::*;
#[cfg(test)]
mod tests;

pub(super) static CACHED_SOCKET_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);
/// `None` = unset (fall back to `GEMINI_REMOTE_PROFILE`); `Some(None)` = explicitly default; `Some(Some(p))` = named profile.
pub(super) static ACTIVE_PROFILE: Mutex<Option<Option<String>>> = Mutex::new(None);
/// Normalizes a profile name (empty string or "default" becomes None).
pub fn normalize_profile(raw: &str) -> Result<Option<String>, String> {
    let p = raw.trim();
    if p.is_empty() || p.eq_ignore_ascii_case("default") {
        return Ok(None);
    }
    if p.len() > 32 {
        return Err(format!("Profile name too long (max 32 chars): {p}"));
    }
    if !p
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!(
            "Profile name may only contain ASCII letters, digits, '-' and '_': {p}"
        ));
    }
    Ok(Some(p.to_string()))
}
/// Sets the active profile for this UI instance and invalidates the cached socket path.
/// Passing `None` explicitly selects the default profile instead of falling back to `GEMINI_REMOTE_PROFILE`.
pub fn set_profile(profile: Option<String>) {
    if let Ok(mut guard) = ACTIVE_PROFILE.lock() {
        *guard = Some(profile);
    }
    invalidate_socket_path();
}
/// Returns the active profile name for this UI instance (None for the default profile).
pub fn active_profile() -> Option<String> {
    if let Ok(guard) = ACTIVE_PROFILE.lock()
        && let Some(explicit) = guard.as_ref()
    {
        return explicit.clone();
    }
    if let Ok(env) = std::env::var("GEMINI_REMOTE_PROFILE")
        && let Ok(Some(p)) = normalize_profile(&env)
    {
        return Some(p);
    }
    None
}
pub(super) fn resolve_socket_path_for_profile(profile: Option<&str>) -> PathBuf {
    let sock_name = match profile {
        Some(p) => format!("gemini-remote-{p}.sock"),
        None => "gemini-remote.sock".to_string(),
    };
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR")
        && !runtime_dir.is_empty()
    {
        let p = PathBuf::from(runtime_dir).join(&sock_name);
        if p.exists() {
            return p;
        }
    }
    if let Ok(cfg_home) = std::env::var("XDG_CONFIG_HOME")
        && !cfg_home.is_empty()
    {
        let base = PathBuf::from(cfg_home).join("gemini-remote");
        return match profile {
            Some(p) => base.join("profiles").join(p).join("daemon.sock"),
            None => base.join("daemon.sock"),
        };
    }
    if let Ok(home) = std::env::var("HOME") {
        let base = PathBuf::from(home).join(".config").join("gemini-remote");
        return match profile {
            Some(p) => base.join("profiles").join(p).join("daemon.sock"),
            None => base.join("daemon.sock"),
        };
    }
    PathBuf::from(format!("/tmp/{sock_name}"))
}
pub(super) fn resolve_socket_path() -> PathBuf {
    resolve_socket_path_for_profile(active_profile().as_deref())
}
/// Resolves the local Go daemon Unix domain socket path (caches the successful path to avoid repeated stat calls).
pub fn socket_path() -> PathBuf {
    if let Ok(guard) = CACHED_SOCKET_PATH.lock()
        && let Some(cached) = guard.as_ref()
    {
        return cached.clone();
    }
    resolve_socket_path()
}
pub(super) fn cache_socket_path(path: &std::path::Path) {
    if let Ok(mut guard) = CACHED_SOCKET_PATH.lock() {
        *guard = Some(path.to_path_buf());
    }
}
pub(super) fn invalidate_socket_path() {
    if let Ok(mut guard) = CACHED_SOCKET_PATH.lock() {
        *guard = None;
    }
}
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct HealthResponse {
    pub ok: bool,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub device_id: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UserProfile {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub given_name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub picture: String,
    #[serde(default)]
    pub tier: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub device_id: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct BardModeOption {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub title_for_picker: String,
    #[serde(default)]
    pub description_for_picker: String,
    #[serde(default)]
    pub mode_name: String,
    #[serde(default)]
    pub full_mode_name: String,
    #[serde(default)]
    pub bard_mode: i32,
    #[serde(default)]
    pub mode_category: i32,
    #[serde(default)]
    pub in_picker: bool,
    #[serde(default)]
    pub requires_advanced: bool,
    #[serde(default)]
    pub supports_thinking: bool,
}
impl BardModeOption {
    /// Concise model name shown on the composer toolbar pill button.
    pub fn pill_label(&self) -> &str {
        if !self.title.is_empty() {
            &self.title
        } else if !self.mode_name.is_empty() {
            &self.mode_name
        } else if !self.title_for_picker.is_empty() {
            &self.title_for_picker
        } else {
            &self.id
        }
    }

    /// Primary title at the top of a popover menu item (original app prioritizes purpose description).
    pub fn picker_heading(&self) -> &str {
        if !self.title_for_picker.is_empty() {
            &self.title_for_picker
        } else if !self.title.is_empty() {
            &self.title
        } else {
            &self.id
        }
    }

    /// Secondary model name/description at the bottom of a popover menu item (e.g. 4 Hydrogen / 4 Neon / 4 Carbon).
    pub fn picker_subtitle(&self) -> String {
        let heading = self.picker_heading().trim();
        let desc = self.description_for_picker.trim();
        if !desc.is_empty() && desc != heading {
            return desc.to_string();
        }
        let title = self.title.trim();
        if !title.is_empty() && title != heading {
            return title.to_string();
        }
        let fallback_desc = self.description.trim();
        if !fallback_desc.is_empty() && fallback_desc != heading {
            fallback_desc.to_string()
        } else {
            String::new()
        }
    }
}
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct ModelsResponse {
    #[serde(default)]
    pub mode_picker_title: String,
    #[serde(default)]
    pub tier: String,
    #[serde(default)]
    pub models: Vec<BardModeOption>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct BotSummary {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub starters: Vec<String>,
    #[serde(default)]
    pub is_custom: bool,
}
#[derive(Debug, Clone, Deserialize)]
pub struct BotsResponse {
    #[serde(default)]
    pub bots: Vec<BotSummary>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct RegisteredDevice {
    #[serde(rename = "DeviceID", default)]
    pub device_id: String,
    #[serde(rename = "DeviceName", default)]
    pub device_name: String,
    #[serde(rename = "RemoteEnabled", default)]
    pub remote_enabled: bool,
    #[serde(rename = "ToolCount", default)]
    pub tool_count: usize,
    #[serde(rename = "Folders", default)]
    pub folders: Option<Vec<String>>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct DevicesResponse {
    #[serde(default)]
    pub devices: Vec<RegisteredDevice>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RemoteMCPServerStatus {
    #[serde(default)]
    pub server_id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub enabled: bool,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ToolExecEvent {
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub call_id: String,
    #[serde(default)]
    pub tool_name: String,
    #[serde(default)]
    pub args_brief: String,
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub timestamp_unix: i64,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub failed: bool,
    #[serde(default)]
    pub viewed_images: Vec<String>,
    #[serde(default)]
    pub search_results: Vec<String>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RemoteStatusSnapshot {
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub remote_enabled: bool,
    #[serde(default)]
    pub punctual_connected: bool,
    #[serde(default)]
    pub active_sessions: Vec<String>,
    #[serde(default)]
    pub running_sessions: Vec<String>,
    #[serde(default)]
    pub current_tool: String,
    #[serde(default)]
    pub current_tool_args: String,
    #[serde(default)]
    pub tool_count: usize,
    #[serde(default)]
    pub connected_folders: Vec<String>,
    #[serde(default)]
    pub mcp_servers: Vec<RemoteMCPServerStatus>,
    #[serde(default)]
    pub recent_events: Vec<ToolExecEvent>,
    #[serde(default)]
    pub last_sync_unix: i64,
    #[serde(default)]
    pub computer_use: Box<ComputerUseState>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
pub struct ComputerUseApp {
    pub id: String,
    #[serde(default)]
    pub name: String,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ComputerUseConsent {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub app: ComputerUseApp,
}
/// State of the daemon computer-use gatekeeper (`internal/computeruse`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ComputerUseState {
    pub enabled: bool,
    pub allow_all_apps: bool,
    pub allowed_apps: Vec<ComputerUseApp>,
    pub blocked_apps: Vec<ComputerUseApp>,
    pub eligibility: String,
    pub active: bool,
    pub session_id: String,
    pub control: String,
    pub request_kind: String,
    pub pending: Option<ComputerUseConsent>,
    pub stopped_reason: String,
    pub fast_mode: bool,
    pub live: LiveInfo,
    /// Plan mode (experimental).
    pub fast_plan: bool,
    /// Button names cannot be read on this PC, so plan mode falls back to normal fast mode.
    pub plan_unready: bool,
    /// System-wide accessibility is enabled, which may slow down Chrome.
    pub a11y_on: bool,
    /// Chrome control (experimental).
    pub chrome: bool,
    pub chrome_has_key: bool,
    /// Missing prerequisite when Chrome control is enabled (key, node, extension).
    pub chrome_need: String,
}
/// Fast mode readiness and estimated monthly usage.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LiveInfo {
    pub has_key: bool,
    pub runs: u32,
    pub usd: f64,
}
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum RemoteEvent {
    Connected,
    Disconnected,
    Status(RemoteStatusSnapshot),
    Tool(ToolExecEvent),
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ConversationSummary {
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub is_agent_chat: bool,
    #[serde(default)]
    pub agent_chat_status: i32,
    #[serde(default)]
    pub conversation_state: i32,
    #[serde(default)]
    pub conversation_type: i32,
    #[serde(default)]
    pub has_unread: bool,
    #[serde(default)]
    pub in_progress: bool,
    #[serde(default)]
    pub timestamp_unix: i64,
    #[serde(default)]
    pub bot_id: String,
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub parent_conversation_id: String,
}
impl ConversationSummary {
    /// Returns whether this is an agent or subagent thread (is_agent_chat or CLIENT_CONVERSATION_TYPE_AGENT/AGENT_GOAL).
    pub fn is_agent_conversation(&self) -> bool {
        self.is_agent_chat || self.conversation_type == 2 || self.conversation_type == 6
    }

    /// Returns whether this is a derived subagent/branched thread rather than a main (pinned/normal) chat.
    pub fn is_subagent_conversation(&self) -> bool {
        !self.parent_conversation_id.is_empty() || (self.is_agent_conversation() && !self.pinned)
    }

    /// Returns whether the server state is running (CLIENT_CONVERSATION_STATE_RUNNING = 2).
    pub fn is_state_running(&self) -> bool {
        self.conversation_state == 2
    }

    /// Returns whether the server state is waiting for user input (CLIENT_CONVERSATION_STATE_WAITING_FOR_USER = 3).
    pub fn is_state_waiting_for_user(&self) -> bool {
        self.conversation_state == 3
    }
}
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct ListConversationsResponse {
    #[serde(default)]
    pub conversations: Vec<ConversationSummary>,
    #[serde(default)]
    pub next_page_token: String,
}
