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


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    pub(super) fn cli_arg_parsing_tray_and_toggle_modes() {
        assert_eq!(
            LaunchConfig::from_args(["gemini-ui".into()]).unwrap().mode,
            LaunchMode::Normal
        );
        assert_eq!(
            LaunchConfig::from_args(["gemini-ui".into(), "--tray".into()])
                .unwrap()
                .mode,
            LaunchMode::StartInTray
        );
        assert_eq!(
            LaunchConfig::from_args(["gemini-ui".into(), "--minimized".into()])
                .unwrap()
                .mode,
            LaunchMode::StartInTray
        );
        assert_eq!(
            LaunchConfig::from_args(["gemini-ui".into(), "--toggle".into()])
                .unwrap()
                .mode,
            LaunchMode::Toggle
        );
        let prof = LaunchConfig::from_args([
            "gemini-ui".into(),
            "--profile".into(),
            "2".into(),
        ])
        .unwrap();
        assert_eq!(prof.profile.as_deref(), Some("2"));
        assert_eq!(
            single_instance_bus_name(prof.profile.as_deref()),
            "com.sam.GeminiUI.p_2"
        );
        assert_eq!(
            single_instance_obj_path(prof.profile.as_deref()),
            "/com/sam/GeminiUI/p_2"
        );
        for (arg, mode) in [
            ("--settings", LaunchMode::Settings),
            ("--ask", LaunchMode::Ask(Ask::Toggle)),
            ("--ask-settings", LaunchMode::Ask(Ask::Settings)),
            ("--ask-stop", LaunchMode::Ask(Ask::Stop)),
            ("--ask-watch", LaunchMode::Ask(Ask::Watch)),
        ] {
            assert_eq!(
                LaunchConfig::from_args(["gemini-ui".into(), arg.into()])
                    .unwrap()
                    .mode,
                mode
            );
        }
        assert!(LaunchConfig::from_args(["gemini-ui".into(), "--help".into()]).is_err());
    }

    #[test]
    pub(super) fn tray_icon_pixmap_dimensions_and_alpha() {
        let (w, h, bytes) = render_gemini_tray_icon(32);
        assert_eq!((w, h), (32, 32));
        assert_eq!(bytes.len(), 32 * 32 * 4);
        // Center pixel (16, 16) is inside the sparkle and should be opaque.
        let center_idx = (16 * 32 + 16) * 4;
        assert!(bytes[center_idx] > 200, "center alpha={}", bytes[center_idx]);
        // Corner pixel (0, 0) should be transparent background.
        assert_eq!(bytes[0], 0);
    }

    #[test]
    pub(super) fn dbusmenu_layout_reflects_locale_and_state() {
        let snap_en = TraySnapshot {
            window_visible: true,
            locale: Locale::En,
            daemon_connected: true,
            remote_enabled: true,
            punctual_connected: true,
            current_tool: String::new(),
            is_streaming: false,
            account_label: "user@example.com".into(),
            profile_badge: "2".into(),
        };
        let (root_id, _, children) = DBusMenu::build_layout(&snap_en, MENU_ID_ROOT, -1, &[]);
        assert_eq!(root_id, MENU_ID_ROOT);
        assert_eq!(children.len(), 10);
        assert_eq!(snap_en.tray_title(), "Gemini [2] · user@example.com");
        assert_eq!(snap_en.account_header(), "[2] user@example.com");
        assert_eq!(snap_en.status_line(), "Remote control: Connected");

        let toggle_props = DBusMenu::item_props(MENU_ID_TOGGLE_WINDOW, &snap_en).unwrap();
        let label = String::try_from(toggle_props.get("label").unwrap().clone()).unwrap();
        assert_eq!(label, "Hide Gemini");

        let snap_en_hidden = TraySnapshot {
            window_visible: false,
            locale: Locale::En,
            daemon_connected: false,
            remote_enabled: false,
            punctual_connected: false,
            current_tool: String::new(),
            is_streaming: true,
            account_label: String::new(),
            profile_badge: String::new(),
        };
        let toggle_props_en = DBusMenu::item_props(MENU_ID_TOGGLE_WINDOW, &snap_en_hidden).unwrap();
        let label_en = String::try_from(toggle_props_en.get("label").unwrap().clone()).unwrap();
        assert_eq!(label_en, "Show Gemini");
        assert!(snap_en_hidden.tooltip_description().contains("Responding..."));

        let snap_ja = TraySnapshot {
            window_visible: true,
            locale: Locale::Ja,
            daemon_connected: true,
            remote_enabled: true,
            punctual_connected: true,
            current_tool: String::new(),
            is_streaming: true,
                    ..TraySnapshot::default()
        };
        let toggle_props_ja = DBusMenu::item_props(MENU_ID_TOGGLE_WINDOW, &snap_ja).unwrap();
        let label_ja = String::try_from(toggle_props_ja.get("label").unwrap().clone()).unwrap();
        assert_eq!(label_ja, "Gemini を隠す");
        assert_eq!(snap_ja.status_line(), "リモート制御: 接続済み");
        assert!(snap_ja.tooltip_description().contains("応答生成中..."));

        let snap_zh = TraySnapshot {
            window_visible: false,
            locale: Locale::Zh,
            daemon_connected: true,
            remote_enabled: false,
            punctual_connected: false,
            current_tool: String::new(),
            is_streaming: false,
                    ..TraySnapshot::default()
        };
        let toggle_props_zh = DBusMenu::item_props(MENU_ID_TOGGLE_WINDOW, &snap_zh).unwrap();
        let label_zh = String::try_from(toggle_props_zh.get("label").unwrap().clone()).unwrap();
        assert_eq!(label_zh, "显示 Gemini");
        assert_eq!(snap_zh.status_line(), "远程控制: 已关闭");
    }
}
