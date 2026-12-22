#![allow(unused_imports)]
use super::*;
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


#[interface(name = "org.kde.StatusNotifierItem")]
impl StatusNotifierItem {
    #[zbus(property)]
    pub(super) async fn category(&self) -> &'static str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    pub(super) async fn id(&self) -> String {
        let badge = self
            .state
            .lock()
            .map(|g| g.snapshot.profile_badge.clone())
            .unwrap_or_default();
        if badge.is_empty() {
            "gemini-ui".to_string()
        } else {
            format!("gemini-ui-{badge}")
        }
    }

    #[zbus(property)]
    pub(super) async fn title(&self) -> String {
        self.state
            .lock()
            .map(|g| g.snapshot.tray_title())
            .unwrap_or_else(|_| "Gemini".to_string())
    }

    #[zbus(property)]
    pub(super) async fn status(&self) -> &'static str {
        "Active"
    }

    #[zbus(property)]
    pub(super) async fn window_id(&self) -> i32 {
        0
    }

    /// Returns an empty string so SNI hosts always render the app-supplied
    /// `icon_pixmap` instead of a stale cached theme icon.
    #[zbus(property)]
    pub(super) async fn icon_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    pub(super) async fn icon_pixmap(&self) -> Vec<PixmapEntry> {
        self.icon_pixmap.clone()
    }

    #[zbus(property)]
    pub(super) async fn icon_theme_path(&self) -> String {
        self.icon_theme_path.clone()
    }

    #[zbus(property)]
    pub(super) async fn overlay_icon_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    pub(super) async fn overlay_icon_pixmap(&self) -> Vec<PixmapEntry> {
        Vec::new()
    }

    #[zbus(property)]
    pub(super) async fn attention_icon_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    pub(super) async fn attention_icon_pixmap(&self) -> Vec<PixmapEntry> {
        Vec::new()
    }

    #[zbus(property)]
    pub(super) async fn attention_movie_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    pub(super) async fn tool_tip(&self) -> ToolTipTuple {
        let (title, desc) = self
            .state
            .lock()
            .map(|g| (g.snapshot.tray_title(), g.snapshot.tooltip_description()))
            .unwrap_or_else(|_| ("Gemini".to_string(), String::new()));
        (String::new(), Vec::new(), title, desc)
    }

    #[zbus(property)]
    pub(super) async fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    pub(super) async fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(MENU_OBJ_PATH).expect("static dbusmenu object path")
    }

    pub(super) async fn activate(&self, _x: i32, _y: i32) {
        let _ = self.action_tx.send(TrayAction::ToggleWindow);
    }

    pub(super) async fn secondary_activate(&self, _x: i32, _y: i32) {
        let _ = self.action_tx.send(TrayAction::NewChat);
    }

    pub(super) async fn context_menu(&self, _x: i32, _y: i32) {
        // Expose context menu via standard DBusMenu (/MenuBar).
    }

    pub(super) async fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(signal)]
    pub(super) async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn new_attention_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn new_overlay_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn new_status(emitter: &SignalEmitter<'_>, status: &str) -> zbus::Result<()>;
}
pub(super) struct DBusMenu {
    pub(super) state: Arc<Mutex<SharedTrayState>>,
    pub(super) action_tx: mpsc::UnboundedSender<TrayAction>,
    pub(super) icon_theme_paths: Vec<String>,
}
impl DBusMenu {
    pub(super) fn item_props(id: i32, snap: &TraySnapshot) -> Option<HashMap<String, OwnedValue>> {
        let mut props = HashMap::new();
        match id {
            MENU_ID_ROOT => {
                insert_str(&mut props, "children-display", "submenu");
            }
            MENU_ID_ACCOUNT => {
                insert_str(&mut props, "label", &snap.account_header());
                props.insert("enabled".into(), OwnedValue::from(false));
                props.insert("visible".into(), OwnedValue::from(true));
            }
            MENU_ID_TOGGLE_WINDOW => {
                let label = if snap.window_visible {
                    t(snap.locale, "Hide Gemini")
                } else {
                    t(snap.locale, "Show Gemini")
                };
                insert_str(&mut props, "label", label);
                props.insert("enabled".into(), OwnedValue::from(true));
                props.insert("visible".into(), OwnedValue::from(true));
            }
            MENU_ID_NEW_CHAT => {
                insert_str(
                    &mut props,
                    "label",
                    t(snap.locale, "New Chat"),
                );
                props.insert("enabled".into(), OwnedValue::from(true));
                props.insert("visible".into(), OwnedValue::from(true));
            }
            MENU_ID_SEP_0 | MENU_ID_SEP_1 | MENU_ID_SEP_2 => {
                insert_str(&mut props, "type", "separator");
                props.insert("visible".into(), OwnedValue::from(true));
            }
            MENU_ID_STATUS => {
                insert_str(&mut props, "label", &snap.status_line());
                props.insert("enabled".into(), OwnedValue::from(false));
                props.insert("visible".into(), OwnedValue::from(true));
            }
            MENU_ID_TOGGLE_REMOTE => {
                insert_str(
                    &mut props,
                    "label",
                    t(snap.locale, "Remote Control"),
                );
                insert_str(&mut props, "toggle-type", "checkmark");
                props.insert(
                    "toggle-state".into(),
                    OwnedValue::from(if snap.remote_enabled { 1i32 } else { 0i32 }),
                );
                props.insert("enabled".into(), OwnedValue::from(snap.daemon_connected));
                props.insert("visible".into(), OwnedValue::from(true));
            }
            MENU_ID_SETTINGS => {
                insert_str(
                    &mut props,
                    "label",
                    t(snap.locale, "Settings"),
                );
                props.insert("enabled".into(), OwnedValue::from(true));
                props.insert("visible".into(), OwnedValue::from(true));
            }
            MENU_ID_QUIT => {
                insert_str(
                    &mut props,
                    "label",
                    t(snap.locale, "Quit"),
                );
                props.insert("enabled".into(), OwnedValue::from(true));
                props.insert("visible".into(), OwnedValue::from(true));
            }
            _ => return None,
        }
        Some(props)
    }

    pub(super) fn filter_props(
        mut props: HashMap<String, OwnedValue>,
        property_names: &[String],
    ) -> HashMap<String, OwnedValue> {
        if property_names.is_empty() {
            return props;
        }
        props.retain(|k, _| property_names.iter().any(|wanted| wanted == k));
        props
    }

    pub(super) fn build_layout(
        snap: &TraySnapshot,
        parent_id: i32,
        recursion_depth: i32,
        property_names: &[String],
    ) -> MenuLayoutNode {
        let root_props = Self::item_props(parent_id, snap)
            .map(|p| Self::filter_props(p, property_names))
            .unwrap_or_default();

        if parent_id != MENU_ID_ROOT || recursion_depth == 0 {
            return (parent_id, root_props, Vec::new());
        }

        let child_ids = [
            MENU_ID_ACCOUNT,
            MENU_ID_SEP_0,
            MENU_ID_TOGGLE_WINDOW,
            MENU_ID_NEW_CHAT,
            MENU_ID_SEP_1,
            MENU_ID_STATUS,
            MENU_ID_TOGGLE_REMOTE,
            MENU_ID_SETTINGS,
            MENU_ID_SEP_2,
            MENU_ID_QUIT,
        ];

        let mut children = Vec::with_capacity(child_ids.len());
        for cid in child_ids {
            if let Some(raw_props) = Self::item_props(cid, snap) {
                let filtered = Self::filter_props(raw_props, property_names);
                if let Ok(val) = OwnedValue::try_from(Value::from((cid, filtered, Vec::<OwnedValue>::new())))
                {
                    children.push(val);
                }
            }
        }
        (MENU_ID_ROOT, root_props, children)
    }
}
#[interface(name = "com.canonical.dbusmenu")]
impl DBusMenu {
    #[zbus(property)]
    pub(super) async fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    pub(super) async fn text_direction(&self) -> &'static str {
        "ltr"
    }

    #[zbus(property)]
    pub(super) async fn status(&self) -> &'static str {
        "normal"
    }

    #[zbus(property)]
    pub(super) async fn icon_theme_path(&self) -> Vec<String> {
        self.icon_theme_paths.clone()
    }

    pub(super) async fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> (u32, MenuLayoutNode) {
        let (revision, snap) = self
            .state
            .lock()
            .map(|g| (g.revision, g.snapshot.clone()))
            .unwrap_or_else(|_| (1, TraySnapshot::default()));
        let layout = Self::build_layout(&snap, parent_id, recursion_depth, &property_names);
        (revision, layout)
    }

    pub(super) async fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let snap = self
            .state
            .lock()
            .map(|g| g.snapshot.clone())
            .unwrap_or_default();
        let mut out = Vec::new();
        for id in ids {
            if let Some(props) = Self::item_props(id, &snap) {
                out.push((id, Self::filter_props(props, &property_names)));
            }
        }
        out
    }

    pub(super) async fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        let snap = self
            .state
            .lock()
            .map(|g| g.snapshot.clone())
            .unwrap_or_default();
        Self::item_props(id, &snap)
            .and_then(|mut props| props.remove(&name))
            .ok_or_else(|| zbus::fdo::Error::Failed(format!("property not found: {id}.{name}")))
    }

    pub(super) async fn event(&self, id: i32, event_id: String, _data: OwnedValue, _timestamp: u32) {
        if event_id != "clicked" {
            return;
        }
        let action = match id {
            MENU_ID_TOGGLE_WINDOW => Some(TrayAction::ToggleWindow),
            MENU_ID_NEW_CHAT => Some(TrayAction::NewChat),
            MENU_ID_TOGGLE_REMOTE => Some(TrayAction::ToggleRemote),
            MENU_ID_SETTINGS => Some(TrayAction::OpenSettings),
            MENU_ID_QUIT => Some(TrayAction::Quit),
            _ => None,
        };
        if let Some(act) = action {
            let _ = self.action_tx.send(act);
        }
    }

    pub(super) async fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, event_id, data, timestamp) in events {
            self.event(id, event_id, data, timestamp).await;
        }
        Vec::new()
    }

    pub(super) async fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    pub(super) async fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(signal)]
    pub(super) async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn items_properties_updated(
        emitter: &SignalEmitter<'_>,
        updated_props: Vec<(i32, HashMap<String, OwnedValue>)>,
        removed_props: Vec<(i32, Vec<String>)>,
    ) -> zbus::Result<()>;
}
/// D-Bus interface for single-instance control (`com.sam.GeminiUI`).
pub(super) struct SingleInstanceBridge {
    pub(super) action_tx: mpsc::UnboundedSender<TrayAction>,
}
#[interface(name = "com.sam.GeminiUI")]
impl SingleInstanceBridge {
    pub(super) async fn show_window(&self) {
        let _ = self.action_tx.send(TrayAction::ShowWindow);
    }

    pub(super) async fn toggle_window(&self) {
        let _ = self.action_tx.send(TrayAction::ToggleWindow);
    }

    pub(super) async fn show_settings(&self) {
        let _ = self.action_tx.send(TrayAction::OpenSettings);
    }

    pub(super) async fn new_chat(&self) {
        let _ = self.action_tx.send(TrayAction::NewChat);
    }

    pub(super) async fn ping(&self) -> bool {
        true
    }
}
pub(super) fn insert_str(map: &mut HashMap<String, OwnedValue>, key: &str, val: &str) {
    if let Ok(ov) = OwnedValue::try_from(Value::from(val)) {
        map.insert(key.to_string(), ov);
    }
}
/// Returns the user's local icon theme directory (`~/.local/share/icons`).
pub(super) fn resolve_icon_theme_path() -> String {
    let base = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| PathBuf::from(h).join(".local").join("share"))
        });
    if let Some(dir) = base {
        let icons = dir.join("icons");
        if icons.is_dir() {
            return icons.to_string_lossy().to_string();
        }
    }
    String::new()
}
