mod capture;
mod chat_notify;
mod chat_view;
mod computer_use;
mod diff_viewer;
mod filepicker;
mod glow;
mod goals_panel;
mod hotkey;
mod i18n;
mod i18n_ru;
mod icons;
mod inspector_inline;
mod inspector_panel;
#[cfg(test)]
mod inspector_tests;
mod ipc;
mod ipc_inspector;
mod ipc_swarm;
mod latex;
mod loading;
mod markdown_view;
mod math_render;
mod modals;
mod pages;
mod popovers;
mod queued_messages;
mod quick;
mod selectable_text;
mod sidebar;
#[cfg(test)]
mod snapshots;
#[cfg(test)]
mod sprint_features_tests;
mod swarm_export;
mod swarm_panel;
mod swarm_viz;
mod theme;
mod tool_inspector;
mod tray;
mod app;

pub(crate) use app::*;

use iced::Task;
use std::time::Duration;
use theme::font_regular;

pub(crate) const CHAT_SCROLL_ID: &str = "chat_scroll";

/// Minimum interval between reparses of markdown whose structure changes during streaming.
pub(crate) const STREAM_REPARSE_INTERVAL: Duration = Duration::from_millis(80);

/// Current scroll position reported by the chat scrollable area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ChatViewport {
    /// Relative position (0 = top, 1 = bottom).
    pub(crate) rel_y: f32,
    /// Scroll offset from the top (px).
    pub(crate) abs_y: f32,
    /// Remaining distance to the bottom (px).
    pub(crate) gap: f32,
    /// Whether the content is tall enough to show the ↓ button.
    pub(crate) overflow: bool,
}
pub(crate) const SEARCH_INPUT_ID: &str = "search_modal_input";
pub(crate) const WELCOME_MAX_WIDTH: f32 = 660.0;
pub(crate) const CONTENT_MAX_WIDTH: f32 = 760.0;
pub(crate) const SIDEBAR_DEFAULT_WIDTH: f32 = 284.0;
pub(crate) const SIDEBAR_MIN_WIDTH: f32 = 220.0;
pub(crate) const SIDEBAR_MAX_WIDTH: f32 = 480.0;
pub(crate) const SIDEBAR_MAIN_MIN_RESERVE: f32 = 360.0;
pub(crate) const MAX_IMAGE_CACHE_ENTRIES: usize = 96;
pub(crate) const MAX_IMAGE_CACHE_BYTES: usize = 96 * 1024 * 1024;
pub(crate) const MAX_FAILED_IMAGE_KEYS: usize = 256;

// Feature mode codes (mapped to server chat options).
pub(crate) const FEATURE_MODE_DEEP_RESEARCH: i32 = 1;

// Official Gemini 1.153 external AI memory extraction prompt (V4).
pub(crate) const IMPORT_EXTERNAL_AI_EXPORT_PROMPT: &str = "\
You are helping me import context from one AI assistant to another. Your job is to go through our past conversations and sum up what you know about me.

In the output, please avoid using any first-person pronouns (I, my, me, mine) and any second-person pronouns (you, your, yours). Instead, refer to the individual you have learned about as \"the user\" or use neutral phrasing.

Preserve the user's words verbatim where possible, especially for instructions and preferences.

Categories (output in this order):
1. Demographics Information: Preferred names, profession, education, and general residence.
2. Interests & Preferences: Sustained, active engagements (not just owning an object or a one-time purchase).
3. Relationships: Confirmed, sustained relationships.
4. Dated Events, Projects & Plans: A log of significant, recent activities.
5. Instructions: Rules I've explicitly asked you to follow going forward, \"always do X\", \"never do Y\", and corrections to your behavior. Only include rules from stored memories, not from conversations.

Format:
Divide the content into the labeled section using the categories above. Try to include verbatim quotes from my prompts that justify each entry.

Output:
- Output ONLY the requested information. Do not include any conversational filler, intro text, or sign-offs.

Finally, complete the sentence \"Imported from: <name>\", where name is ChatGPT, Claude, Grok, etc. This must be the absolute final text in your response.";
pub(crate) const FEATURE_MODE_CANVAS: i32 = 2;
pub(crate) const FEATURE_MODE_FLASHCARDS: i32 = 9;
pub(crate) const FEATURE_MODE_QUIZ: i32 = 10;
pub(crate) const FEATURE_MODE_VIDEO: i32 = 11;
pub(crate) const FEATURE_MODE_IMAGE: i32 = 14;
pub(crate) const FEATURE_MODE_MUSIC: i32 = 21;
pub(crate) const FEATURE_MODE_GUIDED_LEARNING: i32 = 24;

// Thinking level codes.
pub(crate) const THINKING_LOW: i32 = 1;
pub(crate) const THINKING_HIGH: i32 = 2;
pub(crate) const THINKING_MEDIUM: i32 = 4;

pub(crate) fn feature_mode_label(mode: i32) -> Option<&'static str> {
    match mode {
        FEATURE_MODE_DEEP_RESEARCH => Some("Deep Research"),
        FEATURE_MODE_CANVAS => Some("Canvas"),
        FEATURE_MODE_FLASHCARDS => Some("Flashcards"),
        FEATURE_MODE_QUIZ => Some("Quiz"),
        FEATURE_MODE_VIDEO => Some("Create video"),
        FEATURE_MODE_IMAGE => Some("Generate image"),
        FEATURE_MODE_MUSIC => Some("Create music"),
        FEATURE_MODE_GUIDED_LEARNING => Some("Guided Learning"),
        _ => None,
    }
}

fn main() -> iced::Result {
    let mut launch_cfg = match tray::LaunchConfig::from_args(std::env::args()) {
        Ok(cfg) => cfg,
        Err(help) => {
            print!("{help}");
            return Ok(());
        }
    };

    ipc::set_profile(launch_cfg.profile.clone());

    if let tray::LaunchMode::Ask(ask) = launch_cfg.mode {
        if quick::launch(ask) || ask == quick::Ask::Watch {
            return Ok(());
        }
        launch_cfg.mode = tray::LaunchMode::Normal;
    }

    if !launch_cfg.new_window
        && tray::try_activate_existing_instance(launch_cfg.mode, launch_cfg.profile.as_deref())
    {
        return Ok(());
    }

    let _ = capture::cleanup_stale_media_files();

    let start_hidden = !launch_cfg.new_window && launch_cfg.mode == tray::LaunchMode::StartInTray;
    let open_settings = launch_cfg.mode == tray::LaunchMode::Settings;
    let secondary_window = launch_cfg.new_window;
    let initial_conv_id = launch_cfg.initial_conv_id.clone();
    iced::daemon(
        move || {
            let (app, start) = App::new_with_options(
                start_hidden,
                secondary_window,
                initial_conv_id.clone(),
            );
            if open_settings {
                return (app, start.chain(Task::done(Message::OpenSettingsModal)));
            }
            (app, start)
        },
        App::update,
        App::view,
    )
        .title(App::title)
        .subscription(App::subscription)
        .theme(App::theme)
        .default_font(font_regular())
        .run()
}
