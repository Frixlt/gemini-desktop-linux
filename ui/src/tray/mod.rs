#![allow(unused_imports)]
use crate::i18n::{Locale, t};
use crate::quick::Ask;
use iced::futures::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Proxy, connection, interface};


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;
mod part_3;
#[allow(unused_imports)]
pub use part_3::*;
mod part_4;
#[allow(unused_imports)]
pub use part_4::*;

pub(super) const SINGLE_INSTANCE_BUS_NAME: &str = "com.sam.GeminiUI";
pub(super) const SINGLE_INSTANCE_OBJ_PATH: &str = "/com/sam/GeminiUI";
pub(super) const SNI_OBJ_PATH: &str = "/StatusNotifierItem";
pub(super) const MENU_OBJ_PATH: &str = "/MenuBar";
pub(super) const WATCHER_BUS_NAME: &str = "org.kde.StatusNotifierWatcher";
pub(super) const WATCHER_OBJ_PATH: &str = "/StatusNotifierWatcher";
pub(super) const WATCHER_IFACE: &str = "org.kde.StatusNotifierWatcher";
pub(super) fn dbus_profile_suffix(profile: Option<&str>) -> Option<String> {
    let raw = profile?.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("default") {
        return None;
    }
    let sanitized: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    Some(format!("p_{sanitized}"))
}
pub fn single_instance_bus_name(profile: Option<&str>) -> String {
    match dbus_profile_suffix(profile) {
        Some(suf) => format!("{SINGLE_INSTANCE_BUS_NAME}.{suf}"),
        None => SINGLE_INSTANCE_BUS_NAME.to_string(),
    }
}
pub fn single_instance_obj_path(profile: Option<&str>) -> String {
    match dbus_profile_suffix(profile) {
        Some(suf) => format!("{SINGLE_INSTANCE_OBJ_PATH}/{suf}"),
        None => SINGLE_INSTANCE_OBJ_PATH.to_string(),
    }
}
// DBusMenu item IDs
pub(super) const MENU_ID_ROOT: i32 = 0;
pub(super) const MENU_ID_ACCOUNT: i32 = 9;
pub(super) const MENU_ID_SEP_0: i32 = 10;
pub(super) const MENU_ID_TOGGLE_WINDOW: i32 = 1;
pub(super) const MENU_ID_NEW_CHAT: i32 = 2;
pub(super) const MENU_ID_SEP_1: i32 = 3;
pub(super) const MENU_ID_STATUS: i32 = 4;
pub(super) const MENU_ID_TOGGLE_REMOTE: i32 = 5;
pub(super) const MENU_ID_SETTINGS: i32 = 6;
pub(super) const MENU_ID_SEP_2: i32 = 7;
pub(super) const MENU_ID_QUIT: i32 = 8;
/// CLI launch mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchMode {
    Normal,
    StartInTray,
    Toggle,
    /// Open the main window directly with Settings open.
    Settings,
    /// Quick bar mini-window (Wayland layer-shell).
    Ask(Ask),
}
/// CLI launch options (mode + profile + multi-window options).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchConfig {
    pub mode: LaunchMode,
    pub profile: Option<String>,
    pub new_window: bool,
    pub initial_conv_id: Option<String>,
}
impl LaunchConfig {
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut mode = LaunchMode::Normal;
        let mut profile: Option<String> = None;
        let mut new_window = false;
        let mut initial_conv_id: Option<String> = None;
        let mut it = args.into_iter().skip(1);
        while let Some(arg) = it.next() {
            if let Some(val) = arg.strip_prefix("--profile=") {
                profile = crate::ipc::normalize_profile(val)?;
                continue;
            }
            if let Some(val) = arg.strip_prefix("--conv=") {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    initial_conv_id = Some(trimmed.to_string());
                    new_window = true;
                }
                continue;
            }
            match arg.as_str() {
                "--profile" | "-p" => {
                    let Some(val) = it.next() else {
                        return Err("Error: --profile requires a profile name\n".to_string());
                    };
                    profile = crate::ipc::normalize_profile(&val)?;
                }
                "--new-window" | "-w" => {
                    new_window = true;
                }
                "--conv" => {
                    let Some(val) = it.next() else {
                        return Err("Error: --conv requires a conversation ID\n".to_string());
                    };
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        initial_conv_id = Some(trimmed.to_string());
                        new_window = true;
                    }
                }
                "--tray" | "--minimized" | "--background" => mode = LaunchMode::StartInTray,
                "--toggle" => mode = LaunchMode::Toggle,
                "--settings" => mode = LaunchMode::Settings,
                "--ask" => mode = LaunchMode::Ask(Ask::Toggle),
                "--ask-settings" => mode = LaunchMode::Ask(Ask::Settings),
                "--ask-stop" => mode = LaunchMode::Ask(Ask::Stop),
                "--ask-watch" => mode = LaunchMode::Ask(Ask::Watch),
                "-h" | "--help" => {
                    return Err(concat!(
                        "Usage: gemini-ui [OPTIONS]\n\n",
                        "Options:\n",
                        "  -p, --profile <NAME>                Run isolated account profile (e.g. 2, 3, 4, work)\n",
                        "  -w, --new-window                    Open an additional independent window for the same account\n",
                        "  --conv <ID>                         Open a specific conversation in a new window\n",
                        "  --tray, --minimized, --background   Start minimized in the system tray\n",
                        "  --toggle                            Toggle existing window or launch\n",
                        "  --settings                          Open the settings\n",
                        "  --ask                               Open the small Computer Use box, or stop the running task\n",
                        "  --ask-settings                      Open the small box with its settings\n",
                        "  --ask-stop                          Stop the running Computer Use task\n",
                        "  -h, --help                          Show this help message\n",
                    )
                    .to_string());
                }
                _ => {}
            }
        }
        if profile.is_none()
            && let Ok(env) = std::env::var("GEMINI_REMOTE_PROFILE")
        {
            profile = crate::ipc::normalize_profile(&env)?;
        }
        Ok(Self {
            mode,
            profile,
            new_window,
            initial_conv_id,
        })
    }
}
/// If another `gemini-ui` instance with the same profile is already registered on D-Bus, activates/toggles its window and returns `true`.
pub fn try_activate_existing_instance(mode: LaunchMode, profile: Option<&str>) -> bool {
    let bus_name = single_instance_bus_name(profile);
    let obj_path = single_instance_obj_path(profile);
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return false;
    };

    rt.block_on(async move {
        let res = tokio::time::timeout(Duration::from_millis(400), async {
            let conn = Connection::session().await.ok()?;
            let proxy = Proxy::new(
                &conn,
                bus_name.as_str(),
                obj_path.as_str(),
                SINGLE_INSTANCE_BUS_NAME,
            )
            .await
            .ok()?;

            match mode {
                LaunchMode::Settings => {
                    // An older running instance may not implement ShowSettings; fall back to ShowWindow instead of spawning a duplicate.
                    let shown: zbus::Result<()> = proxy.call("ShowSettings", &()).await;
                    if shown.is_err() {
                        let _: () = proxy.call("ShowWindow", &()).await.ok()?;
                    }
                }
                LaunchMode::Normal | LaunchMode::Ask(_) => {
                    let _: () = proxy.call("ShowWindow", &()).await.ok()?;
                }
                LaunchMode::Toggle => {
                    let _: () = proxy.call("ToggleWindow", &()).await.ok()?;
                }
                LaunchMode::StartInTray => {
                    let _: bool = proxy.call("Ping", &()).await.ok()?;
                }
            }
            Some(())
        })
        .await;
        matches!(res, Ok(Some(())))
    })
}
/// Live app state snapshot displayed in the tray icon and menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraySnapshot {
    pub window_visible: bool,
    pub locale: Locale,
    pub daemon_connected: bool,
    pub remote_enabled: bool,
    pub punctual_connected: bool,
    pub current_tool: String,
    pub is_streaming: bool,
    pub account_label: String,
    pub profile_badge: String,
}
impl Default for TraySnapshot {
    fn default() -> Self {
        let profile_badge = crate::ipc::active_profile().unwrap_or_default();
        let account_label = if profile_badge.is_empty() {
            "Default".to_string()
        } else {
            format!("Profile {profile_badge}")
        };
        Self {
            window_visible: true,
            locale: Locale::from_env(),
            daemon_connected: false,
            remote_enabled: false,
            punctual_connected: false,
            current_tool: String::new(),
            is_streaming: false,
            account_label,
            profile_badge,
        }
    }
}
impl TraySnapshot {
    pub(super) fn tray_title(&self) -> String {
        let acct = self.account_label.trim();
        let badge = self.profile_badge.trim();
        match (badge.is_empty(), acct.is_empty()) {
            (true, true) => "Gemini".to_string(),
            (true, false) => format!("Gemini · {acct}"),
            (false, true) => format!("Gemini [{badge}]"),
            (false, false) => format!("Gemini [{badge}] · {acct}"),
        }
    }

    pub(super) fn account_header(&self) -> String {
        let acct = self.account_label.trim();
        let badge = self.profile_badge.trim();
        match (badge.is_empty(), acct.is_empty()) {
            (true, true) => "Gemini (default)".to_string(),
            (true, false) => acct.to_string(),
            (false, true) => format!("Profile {badge}"),
            (false, false) => format!("[{badge}] {acct}"),
        }
    }

    pub(super) fn status_line(&self) -> String {
        if !self.daemon_connected {
            return t(self.locale, "Daemon disconnected")
            .to_string();
        }
        if !self.current_tool.is_empty() {
            return match self.locale {
                Locale::Ko => crate::i18n::ko_fmt1("running_tool", &self.current_tool),
                Locale::En => format!("Running tool: {}", self.current_tool),
                Locale::Ja => format!("ツール実行中: {}", self.current_tool),
                Locale::Zh => format!("正在运行工具: {}", self.current_tool),
                Locale::Ru => format!("Выполняется инструмент: {}", self.current_tool),
            };
        }
        if self.remote_enabled {
            if self.punctual_connected {
                t(self.locale, "Remote control: Connected")
                .to_string()
            } else {
                t(self.locale, "Remote control: Standby")
                .to_string()
            }
        } else {
            t(self.locale, "Remote control: Off")
            .to_string()
        }
    }

    pub(super) fn tooltip_description(&self) -> String {
        let base = self.status_line();
        if self.is_streaming {
            match self.locale {
                Locale::Ko => crate::i18n::ko_fmt1("responding", &base),
                Locale::En => format!("{base} · Responding..."),
                Locale::Ja => format!("{base} · 応答生成中..."),
                Locale::Zh => format!("{base} · 正在回复..."),
                Locale::Ru => format!("{base} · Генерация ответа..."),
            }
        } else {
            base
        }
    }
}
/// User actions emitted from the tray to the main app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    ToggleWindow,
    NewChat,
    ToggleRemote,
    OpenSettings,
    Quit,
}
/// Subscription events sent from the tray service to `App::update`.
#[derive(Debug, Clone)]
pub enum TrayEvent {
    Ready {
        available: bool,
        updater: Option<TrayUpdateSender>,
    },
    WatcherAvailabilityChanged(bool),
    Action(TrayAction),
}
/// Lightweight sender handle for asynchronously updating tray state from `App`.
#[derive(Debug, Clone)]
pub struct TrayUpdateSender {
    pub(super) tx: watch::Sender<TraySnapshot>,
}
impl TrayUpdateSender {
    /// Updates the snapshot only when values actually change to avoid unnecessary allocations and D-Bus signals.
    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &self,
        window_visible: bool,
        locale: Locale,
        daemon_connected: bool,
        remote_enabled: bool,
        punctual_connected: bool,
        current_tool: &str,
        is_streaming: bool,
        account_label: &str,
        profile_badge: &str,
    ) {
        self.tx.send_if_modified(|cur| {
            if cur.window_visible == window_visible
                && cur.locale == locale
                && cur.daemon_connected == daemon_connected
                && cur.remote_enabled == remote_enabled
                && cur.punctual_connected == punctual_connected
                && cur.current_tool == current_tool
                && cur.is_streaming == is_streaming
                && cur.account_label == account_label
                && cur.profile_badge == profile_badge
            {
                return false;
            }
            cur.window_visible = window_visible;
            cur.locale = locale;
            cur.daemon_connected = daemon_connected;
            cur.remote_enabled = remote_enabled;
            cur.punctual_connected = punctual_connected;
            if cur.current_tool != current_tool {
                cur.current_tool.clear();
                cur.current_tool.push_str(current_tool);
            }
            cur.is_streaming = is_streaming;
            if cur.account_label != account_label {
                cur.account_label.clear();
                cur.account_label.push_str(account_label);
            }
            if cur.profile_badge != profile_badge {
                cur.profile_badge.clear();
                cur.profile_badge.push_str(profile_badge);
            }
            true
        });
    }
}
pub(super) type PixmapEntry = (i32, i32, Vec<u8>);
pub(super) type ToolTipTuple = (String, Vec<PixmapEntry>, String, String);
pub(super) type MenuLayoutNode = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);
pub(super) struct SharedTrayState {
    pub(super) snapshot: TraySnapshot,
    pub(super) revision: u32,
}
pub(super) struct StatusNotifierItem {
    pub(super) state: Arc<Mutex<SharedTrayState>>,
    pub(super) action_tx: mpsc::UnboundedSender<TrayAction>,
    pub(super) icon_pixmap: Vec<PixmapEntry>,
    pub(super) icon_theme_path: String,
}
