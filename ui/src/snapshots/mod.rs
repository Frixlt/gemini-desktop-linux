#![allow(unused_imports)]
//! Headless UI snapshot harness.
//!
//! Renders `App::view()` with the software renderer into PNG files without a
//! real window, daemon, or account. Useful for visual checks after UI edits
//! or comparing before/after changes on a headless CI runner.
//! Does nothing when `GEMINI_UI_SNAPSHOT_DIR` is unset, so regular `cargo test`
//! runs are unaffected.
//!
//! ```sh
//! GEMINI_UI_SNAPSHOT_DIR=/tmp/gemini-ui-shots cargo test snapshots
//! # Only specific screens: GEMINI_UI_SNAPSHOT_ONLY=chat,settings
//! ```

use std::path::PathBuf;

use iced::{Size, window};
use iced_test::Simulator;
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::i18n::Locale;
use crate::theme::{AppTheme, ThemeMode, font_regular};
use crate::{ActiveSection, App, ChatMessage};


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;

pub(super) const WINDOW: (f32, f32) = (1230.0, 1390.0);
pub(super) fn out_dir() -> Option<PathBuf> {
    std::env::var_os("GEMINI_UI_SNAPSHOT_DIR").map(PathBuf::from)
}
pub(super) fn wanted(name: &str) -> bool {
    match std::env::var("GEMINI_UI_SNAPSHOT_ONLY") {
        Ok(only) if !only.trim().is_empty() => only.split(',').any(|p| name.contains(p.trim())),
        _ => true,
    }
}
pub(super) fn de<T: DeserializeOwned>(value: serde_json::Value) -> T {
    serde_json::from_value(value).expect("deserialize snapshot sample data")
}
pub(super) const SAMPLE_ANSWER: &str = "## Fibonacci Implementation\n\nAn iterative solution runs in **O(n)** time. Use `checked_add` to catch overflow and return `None` if it overflows.\n\n```rust\n/// Returns the nth Fibonacci number, or None if it overflows u64.\npub fn fib(n: u32) -> Option<u64> {\n    let (mut a, mut b) = (0u64, 1u64);\n    for _ in 0..n {\n        let next = a.checked_add(b)?; // overflow check\n        a = b;\n        b = next;\n    }\n    Some(a)\n}\n```\n\nHere is the diff of the change:\n\n```diff\n- let next = a + b;\n+ let next = a.checked_add(b)?;\n  a = b;\n```\n\nVery long single-line commands scroll horizontally.\n\n```bash\ncargo test --manifest-path ui/Cargo.toml --all-targets --no-fail-fast -- --nocapture --test-threads=1 2>&1 | tee /tmp/gemini-ui-test.log | grep -E 'test result|panicked|FAILED' # very long single line\n```\n\n| Input | Result | Notes |\n| --- | --- | --- |\n| `fib(10)` | `Some(55)` | ok |\n| `fib(93)` | `Some(12200160415121876738)` | max u64 value |\n| `fib(94)` | `None` | overflow |\n\n1. Compute small inputs directly.\n2. Move larger inputs to `u128` or `num-bigint`.\n\n> Note: Recursive implementations slow down as call depth grows.\n";

/// Builds a mock-populated App matching a real logged-in state without a daemon or account.
pub(super) fn sample_app(mode: ThemeMode) -> App {
    let (mut app, _) = App::new(true);
    app.theme_mode = mode;
    app.palette = AppTheme::load_with_mode(mode, false);
    app.cached_iced_theme = app.palette.to_iced_theme();
    app.daemon_connected = true;
    app.daemon_connecting = false;
    app.daemon_label = "Connected".into();
    app.window_width = WINDOW.0;
    app.window_height = WINDOW.1;
    app.conversations_loading = false;
    app.models_loading = false;
    app.profile = de(json!({
        "name": "Alex Kim", "given_name": "Alex", "email": "alex@example.com",
        "tier": "Google AI Pro", "device_name": "sample-laptop"
    }));
    app.devices = de(json!([
        {"device_id": "dev-a", "device_name": "sample-laptop", "remote_enabled": true, "tool_count": 12,
         "folders": ["/home/alex/projects"]},
        {"device_id": "dev-b", "device_name": "office-desktop", "remote_enabled": false, "tool_count": 0}
    ]));
    app.selected_device_id = Some("dev-a".into());
    app.remote_status = de(json!({
        "device_id": "dev-a", "device_name": "sample-laptop", "remote_enabled": true,
        "punctual_connected": true, "tool_count": 12,
        "connected_folders": ["/home/alex/projects"]
    }));
    app.models = de(json!([
        {"id": "fast", "title": "Fast", "description": "Answers everyday tasks quickly", "title_for_picker": "Fast",
         "description_for_picker": "Answers everyday tasks quickly", "in_picker": true},
        {"id": "think", "title": "Thinking", "description": "Reasons through complex problems deeply", "title_for_picker": "Thinking",
         "description_for_picker": "Reasons through complex problems deeply", "in_picker": true, "supports_thinking": true},
        {"id": "pro", "title": "Pro", "description": "Advanced math and coding", "title_for_picker": "Pro",
         "description_for_picker": "Advanced math and coding", "in_picker": true, "requires_advanced": true,
         "supports_thinking": true}
    ]));
    app.selected_model_id = Some("think".into());
    app.conversations = de(json!([
        {"conversation_id": "c1", "title": "Rust Fibonacci implementation", "pinned": true, "timestamp_unix": 1796900000},
        {"conversation_id": "c2", "title": "Weekly meeting notes summary and follow-ups", "has_unread": true, "timestamp_unix": 1796890000},
        {"conversation_id": "c3", "title": "Remote repository cleanup task", "is_agent_chat": true, "in_progress": true,
         "timestamp_unix": 1796880000},
        {"conversation_id": "c4", "title": "Trip itinerary planning", "timestamp_unix": 1796800000},
        {"conversation_id": "c5", "title": "A very long English conversation title that should be elided nicely",
         "timestamp_unix": 1796700000}
    ]));
    app.bots = de(json!([
        {"id": "g1", "name": "Coding partner", "description": "Helps with code review and debugging", "is_custom": false},
        {"id": "g2", "name": "Writing helper", "description": "Polishes and refines drafts", "is_custom": true}
    ]));
    app.notebooks = de(json!([
        {"id": "n1", "title": "Product research", "emoji": "📚", "description": "Competitor analysis notes",
         "source_count": 4, "updated_at_unix": 1796890000},
        {"id": "n2", "title": "Meeting memos", "emoji": "📝", "source_count": 1, "updated_at_unix": 1796800000}
    ]));
    app.schedules = de(json!([
        {"id": "s1", "title": "Morning news briefing", "prompt": "Summarize today's top tech news",
         "schedule_type": "daily", "time_of_day": "08:00", "schedule_desc": "Daily at 08:00", "enabled": true,
         "last_run_unix": 1796870000, "last_status": "succeeded", "last_excerpt": "Summarized 5 top stories for today."},
        {"id": "s2", "title": "Weekly repo check", "prompt": "Summarize open issues", "schedule_type": "weekly",
         "time_of_day": "09:30", "schedule_desc": "Mondays at 09:30", "enabled": false, "is_remote": true}
    ]));
    app.recommended_schedules = de(json!([
        {"id": "r1", "title": "Daily agenda summary", "description": "Recap your schedule every morning", "prompt": "Summarize today's schedule"},
        {"id": "r2", "title": "Weekly retrospective", "description": "Reflect on the past week", "prompt": "Weekly retro"}
    ]));
    app.library_items = de(json!([
        {"id": "l1", "kind": "document", "title": "Quarterly report draft", "content_preview": "1. Overview\n2. Results",
         "created_at_unix": 1796890000},
        {"id": "l2", "kind": "code", "title": "fib.rs", "content_preview": "pub fn fib(n: u32) -> Option<u64>",
         "created_at_unix": 1796880000},
        {"id": "l3", "kind": "image", "title": "Mountain landscape illustration", "created_at_unix": 1796870000}
    ]));
    app.usage_info = Some(de(json!({
        "buckets": [
            {"bucket_type": 1, "label": "Thinking", "used_ratio": 0.42, "reset_at_unix": 1796950000,
             "remaining_val": 58, "max_val": 100},
            {"bucket_type": 2, "label": "Pro", "used_ratio": 0.91, "reset_at_unix": 1796950000,
             "remaining_val": 9, "max_val": 100}
        ],
        "notice_text": "Limits reset periodically."
    })));
    app.skills = de(json!([
        {"skill_id": "k1", "display_name": "Code review", "description": "Reviews proposed changes", "enabled": true},
        {"skill_id": "k2", "display_name": "Meeting summary", "description": "Summarizes meeting notes", "enabled": false,
         "is_draft": true}
    ]));
    app.skills_loaded = true;
    app
}
pub(super) fn sample_chat(app: &mut App) {
    app.active_conv_id = Some("c1".into());
    app.active_title = "Rust Fibonacci implementation".into();
    app.messages.push(ChatMessage::user(
        "Write a Fibonacci function in Rust and explain how to prevent u64 overflow".into(),
        Vec::new(),
    ));
    let mut answer = ChatMessage::model(
        SAMPLE_ANSWER.into(),
        "Let's break this down: write an iterative implementation first, then handle overflow with checked_add.".into(),
        "Gemini 3 Pro".into(),
    );
    answer.thoughts_expanded = true;
    answer.tool_activities = de(json!([
        {"id": "t1", "name": "run_command", "action": "Run", "summary": "cargo test --quiet",
         "tool_name": "run_command"},
        {"id": "t2", "name": "read_file", "action": "Read", "summary": "ui/src/main.rs", "tool_name": "read_file"}
    ]));
    answer.follow_up = Some(de(json!({"label": "Show u128 version", "query": "Show me the u128 version too"})));
    app.messages.push(answer);
}
pub(super) fn shoot(app: &App, name: &str) {
    shoot_element(app, app.view(window::Id::unique()), name);
}
pub(super) fn shoot_element(app: &App, view: iced::Element<'_, crate::Message>, name: &str) {
    shoot_sized(view, WINDOW, &app.cached_iced_theme, name);
}
/// Render a view at an explicit size (also used by `quick` snapshots).
pub(crate) fn shoot_sized<M>(
    view: iced::Element<'_, M>,
    size: (f32, f32),
    theme: &iced::Theme,
    name: &str,
) {
    let Some(dir) = out_dir() else { return };
    if !wanted(name) {
        return;
    }
    std::fs::create_dir_all(&dir).expect("create snapshot directory");
    let settings = iced_test::core::Settings {
        default_font: font_regular(),
        ..iced_test::core::Settings::default()
    };
    let mut sim = Simulator::with_size(settings, Size::new(size.0, size.1), view);
    let snapshot = sim.snapshot(theme).expect("render snapshot");
    // `matches_image` only writes when the file is missing, so remove prior output first.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.starts_with(&format!("{name}-")) && file.ends_with(".png") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    snapshot
        .matches_image(dir.join(format!("{name}.png")))
        .expect("save snapshot");
}
pub(crate) const MODES: [(ThemeMode, &str); 3] = [
    (ThemeMode::Light, "light"),
    (ThemeMode::Dark, "dark"),
    (ThemeMode::System, "system"),
];
#[test]
pub(super) fn chat_screen_snapshots() {
    if out_dir().is_none() {
        return;
    }
    for (mode, tag) in MODES {
        let app = sample_app(mode);
        shoot(&app, &format!("welcome-{tag}"));

        let mut app = sample_app(mode);
        sample_chat(&mut app);
        shoot(&app, &format!("chat-{tag}"));

        app.error_banner = Some("Streaming error: connection lost".into());
        app.toast = Some(("Copied to clipboard".into(), 3));
        shoot(&app, &format!("chat-banner-toast-{tag}"));
    }
}
/// The sidebar footer profile line varies widely by width, locale, and remote status.
#[test]
pub(super) fn sidebar_footer_snapshots() {
    if out_dir().is_none() {
        return;
    }
    let cases: [(&str, Locale, f32, &str); 7] = [
        ("ko", Locale::Ko, crate::SIDEBAR_DEFAULT_WIDTH, ""),
        ("ru", Locale::Ru, crate::SIDEBAR_DEFAULT_WIDTH, ""),
        ("ru-narrow-running", Locale::Ru, crate::SIDEBAR_MIN_WIDTH, "run_command"),
        ("en-narrow", Locale::En, crate::SIDEBAR_MIN_WIDTH, ""),
        ("en-wide", Locale::En, 360.0, ""),
        ("ko-running", Locale::Ko, crate::SIDEBAR_DEFAULT_WIDTH, "run_command"),
        ("ja-narrow-running", Locale::Ja, crate::SIDEBAR_MIN_WIDTH, "search_files"),
    ];
    for (name, locale, width, tool) in cases {
        let mut app = sample_app(ThemeMode::Light);
        app.locale = locale;
        app.sidebar_width = width;
        app.remote_status.current_tool = tool.into();
        shoot(&app, &format!("footer-{name}"));
    }
}
#[test]
pub(super) fn popover_snapshots() {
    if out_dir().is_none() {
        return;
    }
    pub(super) type Open = fn(&mut App);
    let popovers: [(&str, Open); 9] = [
        ("model-menu", |a| a.model_menu_open = true),
        ("thinking-submenu", |a| {
            a.model_menu_open = true;
            a.thinking_submenu_open = true;
        }),
        ("tools-menu", |a| a.tools_menu_open = true),
        ("more-menu", |a| a.more_menu_open = true),
        ("filter-menu", |a| a.filter_menu_open = true),
        ("settings-menu", |a| a.settings_menu_open = true),
        ("settings-theme-sub", |a| {
            a.settings_menu_open = true;
            a.settings_theme_sub = true;
        }),
        ("conv-menu", |a| a.conv_menu_target = Some("c2".into())),
        ("header-conv-menu", |a| a.header_conv_menu_open = true),
    ];
    for (mode, tag) in MODES {
        for (name, open) in popovers {
            let mut app = sample_app(mode);
            sample_chat(&mut app);
            open(&mut app);
            shoot(&app, &format!("popover-{name}-{tag}"));
        }
        let mut app = sample_app(mode);
        app.device_menu_open = true;
        shoot(&app, &format!("popover-device-menu-{tag}"));
    }
}
#[test]
pub(super) fn modal_snapshots() {
    if out_dir().is_none() {
        return;
    }
    for (mode, tag) in MODES {
        let mut app = sample_app(mode);
        sample_chat(&mut app);
        app.settings_modal_open = true;
        shoot(&app, &format!("modal-settings-{tag}"));

        let mut app = sample_app(mode);
        sample_chat(&mut app);
        app.search_modal_open = true;
        app.search_query = "Fibonacci".into();
        app.search_hits = de(json!([
            {"conversation_id": "c1", "title": "Rust Fibonacci implementation",
             "snippet": "An iterative solution runs in O(n) time", "request_id": "r1"},
            {"conversation_id": "c4", "title": "Trip itinerary planning", "snippet": "A schedule growing like the Fibonacci sequence", "request_id": "r2"}
        ]));
        shoot(&app, &format!("modal-search-{tag}"));

        let mut app = sample_app(mode);
        sample_chat(&mut app);
        app.debug_info_msg_idx = Some(1);
        shoot(&app, &format!("modal-debug-info-{tag}"));

        let mut app = sample_app(mode);
        app.active_section = ActiveSection::Notebooks;
        app.notebook_editor_open = true;
        app.editing_notebook = app.notebooks[0].clone();
        shoot(&app, &format!("modal-notebook-editor-{tag}"));
    }
}
#[test]
pub(super) fn page_snapshots() {
    if out_dir().is_none() {
        return;
    }
    let pages = [
        ("library", ActiveSection::Library),
        ("images", ActiveSection::Images),
        ("schedules", ActiveSection::Schedules),
        ("student", ActiveSection::Student),
        ("notebooks", ActiveSection::Notebooks),
        ("gems", ActiveSection::GemsHub),
        ("videos", ActiveSection::Videos),
        ("personalize", ActiveSection::Personalize),
        ("usage", ActiveSection::UsageLimits),
    ];
    for (mode, tag) in MODES {
        for (name, section) in &pages {
            let mut app = sample_app(mode);
            app.active_section = section.clone();
            shoot(&app, &format!("page-{name}-{tag}"));
        }
    }
}
