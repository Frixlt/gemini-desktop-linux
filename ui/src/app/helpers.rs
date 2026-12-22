#![allow(unused_imports)]
use super::*;
use crate::capture::VoiceRecorder;
use crate::i18n::{LanguagePref, Locale, t};
use crate::ipc::{
    AccountProfileInfo, AccountsListResponse, BardModeOption, BotSummary, BotsResponse,
    BrowserSettingsResponse, ChatStreamChunk, ChatStreamRequest, CollapsedBrowserBlock,
    ConversationSummary, ConversationTurn, DevicesResponse, ElicitationsGroup, FollowUpPrompt,
    GeminiQuotaResult, GeneratedImage, HealthResponse, ImportEntry, LibraryEntry, LibraryResponse,
    ListConversationsResponse, ListSkillsResponse, ListTurnsResponse, ModelsResponse,
    MonothreadConversation, MonothreadTopicCluster, Notebook, NotebooksResponse,
    ProxyConfigResponse, ProxyTestResponse, RecommendedSchedule, RegisteredDevice, RemoteEvent,
    RemoteSkill, RemoteStatusSnapshot, RemoteToolActivity, ResponseSegmentBreak,
    ScheduleRunResult, ScheduledTask, SchedulesResponse, SearchHit, SearchResponse, ShareResponse,
    StreamEvent, ToolConfirmation, TurnArtifact, TurnAttachment, UIPreferences, UsageInfo,
    UserProfile, VegaTaskActionRequest, VegaTaskActionResponse, VegaTaskRun,
};
use crate::theme::{AppTheme, ThemeMode, font_regular};
use crate::{
    capture, chat_notify, chat_view, computer_use, diff_viewer, filepicker, goals_panel, hotkey,
    i18n, icons, inspector_panel, ipc, ipc_inspector, loading, markdown_view, modals, pages,
    popovers, queued_messages, quick, selectable_text, sidebar, theme, tool_inspector, tray,
};
use iced::widget::{
    button, canvas, container, image, markdown, mouse_area, operation, row, space, stack,
    text_editor,
};
use iced::{
    Background, Border, Color, Element, Event, Fill, Length, Size, Subscription, Task, Theme,
    clipboard, event, keyboard, mouse, system, task, time, window,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(crate) fn card_style(bg: Color, border_col: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            radius: 16.0.into(),
            width: 1.0,
            color: border_subtle_or(border_col),
        },
        ..container::Style::default()
    }
}

pub(crate) fn border_subtle_or(c: Color) -> Color {
    c
}

/// Clamps sidebar width to min/max bounds while reserving minimum space for the main view.
pub(crate) fn clamp_sidebar_width(desired: f32, window_width: f32) -> f32 {
    let max_w = if window_width > 0.0 {
        (window_width - SIDEBAR_MAIN_MIN_RESERVE).clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH)
    } else {
        SIDEBAR_MAX_WIDTH
    };
    desired.round().clamp(SIDEBAR_MIN_WIDTH, max_w)
}

/// Computes single-line truncation width budget (ASCII=1, non-ASCII=2) proportional to sidebar width.
pub(crate) fn sidebar_text_units(sidebar_width: f32, base_units: usize) -> usize {
    let delta_px = sidebar_width - SIDEBAR_DEFAULT_WIDTH;
    ((base_units as f32) + delta_px / 7.5)
        .round()
        .clamp(12.0, 96.0) as usize
}

/// Truncates a sidebar conversation title with `…` to fit one line.
pub(crate) fn truncate_single_line(s: &str, max_units: usize) -> String {
    let single = s.replace(['\n', '\r'], " ");
    let mut units = 0usize;
    let mut out = String::new();
    for ch in single.chars() {
        let w = if ch.is_ascii() { 1 } else { 2 };
        if units + w > max_units {
            out.push('…');
            return out;
        }
        out.push(ch);
        units += w;
    }
    out
}

pub(crate) fn ghost_btn_style(
    status: button::Status,
    hover_bg: Color,
    fg: Color,
    radius: f32,
) -> button::Style {
    button::Style {
        background: if matches!(status, button::Status::Hovered) {
            Some(Background::Color(hover_bg))
        } else {
            None
        },
        text_color: fg,
        border: Border {
            radius: radius.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

/// Extracts the trailing `@query` if the user is typing a mention at the end of the composer.
/// Parses pasted clipboard text and returns existing local file paths when
/// every non-empty line refers to a valid local file (not a URL or directory).
pub(crate) fn extract_pasted_local_file_paths(raw: &str) -> Vec<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for raw_line in trimmed.lines() {
        let mut line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if (line.starts_with('\'') && line.ends_with('\'') && line.len() >= 2)
            || (line.starts_with('"') && line.ends_with('"') && line.len() >= 2)
        {
            line = &line[1..line.len() - 1];
        }
        let low = line.to_ascii_lowercase();
        if low.starts_with("http://")
            || low.starts_with("https://")
            || low.starts_with("ftp://")
            || low.starts_with("mailto:")
            || low.starts_with("data:")
        {
            return Vec::new();
        }
        let candidate = if low.starts_with("file://") {
            let parsed = capture::parse_clipboard_file_uris(line);
            if parsed.len() != 1 {
                return Vec::new();
            }
            parsed.into_iter().next().unwrap()
        } else if let Some(rest) = line.strip_prefix("~/") {
            match std::env::var_os("HOME") {
                Some(home) if !home.is_empty() => PathBuf::from(home).join(rest),
                _ => return Vec::new(),
            }
        } else if line.starts_with('/') {
            PathBuf::from(line)
        } else {
            return Vec::new();
        };

        match std::fs::metadata(&candidate) {
            Ok(meta) if meta.is_file() => out.push(candidate),
            _ => return Vec::new(),
        }
    }
    out
}

pub(crate) fn extract_mention_query(text: &str) -> Option<String> {
    let trimmed = text.trim_end_matches('\n');
    let last_token = trimmed.rsplit([' ', '\n', '\t']).next()?;
    let rest = last_token.strip_prefix('@')?;
    if rest.chars().count() <= 24 {
        Some(rest.to_string())
    } else {
        None
    }
}

/// Replaces only the `@query` token with `@{name}`, preserving any trailing text.
pub(crate) fn replace_mention_token(current: &str, name: &str, query: Option<&str>) -> String {
    let at_idx = query
        .and_then(|q| {
            let needle = format!("@{q}");
            current.rfind(&needle)
        })
        .or_else(|| current.rfind('@'));

    if let Some(idx) = at_idx {
        let prefix = &current[..idx];
        let after_at = &current[idx + 1..];
        let token_len = after_at
            .find([' ', '\n', '\t'])
            .unwrap_or(after_at.len());
        let tail = &after_at[token_len..];
        if tail.trim_end_matches('\n').is_empty() {
            format!("{prefix}@{name} ")
        } else {
            format!("{prefix}@{name}{tail}")
        }
    } else {
        let base = current.trim_end_matches('\n');
        format!("{base}@{name} ")
    }
}

/// Validates that an external link uses an allowed scheme (`http://` or `https://`).
pub(crate) fn is_safe_external_url(url: &str) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && !trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Launches `xdg-open` with detached stdio and reaps it on a background thread to avoid `<defunct>` zombies.
pub(crate) fn spawn_xdg_open(target: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
    let mut child = std::process::Command::new("xdg-open")
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let _ = std::thread::Builder::new()
        .name("xdg-open-reaper".into())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}

/// Opens an external URL from markdown or buttons via `xdg-open` after scheme validation.
pub(crate) fn open_safe_external_url(url: &str) -> bool {
    let trimmed = url.trim();
    if !is_safe_external_url(trimmed) {
        return false;
    }
    spawn_xdg_open(trimmed).is_ok()
}

/// Resolves a `file://` or `local://` link to a validated local absolute path.
pub(crate) fn resolve_local_file_link(url: &str) -> Option<PathBuf> {
    let trimmed = url.trim();
    let path = if let Some(p) = trimmed.strip_prefix("local://") {
        if p.is_empty() || p.contains('\0') {
            return None;
        }
        PathBuf::from(p)
    } else {
        filepicker::file_uri_to_path(trimmed)?
    };
    if !path.is_absolute() || !path.exists() {
        return None;
    }
    Some(path)
}

/// Reveals the file in the file manager (`org.freedesktop.FileManager1.ShowItems` first, falling back to `xdg-open` on its parent folder).
pub(crate) fn show_path_in_folder(path: PathBuf) {
    let fallback_dir = path
        .parent()
        .filter(|p| p.exists())
        .unwrap_or(path.as_path())
        .to_path_buf();
    let uri = format!("file://{}", path.display());
    std::thread::spawn(move || {
        let dbus_ok = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()
            .and_then(|rt| {
                rt.block_on(async move {
                    let conn = zbus::Connection::session().await.ok()?;
                    conn.call_method(
                        Some("org.freedesktop.FileManager1"),
                        "/org/freedesktop/FileManager1",
                        Some("org.freedesktop.FileManager1"),
                        "ShowItems",
                        &(vec![uri], String::new()),
                    )
                    .await
                    .ok()
                })
            })
            .is_some();
        if !dbus_ok {
            let _ = spawn_xdg_open(&fallback_dir);
        }
    });
}

/// Formats a Unix-second reset timestamp into a human-readable label for the current UI locale.
pub(crate) fn format_reset_time(reset_unix: i64, loc: Locale) -> String {
    if reset_unix <= 0 {
        return t(loc, "Resets periodically").to_string();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let diff = reset_unix - now;
    if diff <= 0 {
        return t(loc, "Resets soon").to_string();
    }
    let hours = diff / 3600;
    let mins = (diff % 3600) / 60;
    match loc {
        Locale::Ko => {
            if hours >= 24 {
                let days = hours / 24;
                let rem_h = hours % 24;
                crate::i18n::ko_fmt2("reset_dh", &days.to_string(), &rem_h.to_string())
            } else if hours > 0 {
                crate::i18n::ko_fmt2("reset_hm", &hours.to_string(), &mins.to_string())
            } else {
                crate::i18n::ko_fmt1("reset_m", &mins.max(1).to_string())
            }
        }
        Locale::En => {
            if hours >= 24 {
                let days = hours / 24;
                let rem_h = hours % 24;
                format!("Resets in about {days}d {rem_h}h")
            } else if hours > 0 {
                format!("Resets in about {hours}h {mins}m")
            } else {
                format!("Resets in about {}m", mins.max(1))
            }
        }
        Locale::Ja => {
            if hours >= 24 {
                let days = hours / 24;
                let rem_h = hours % 24;
                format!("約 {days}日 {rem_h}時間後にリセット")
            } else if hours > 0 {
                format!("約 {hours}時間 {mins}分後にリセット")
            } else {
                format!("約 {}分後にリセット", mins.max(1))
            }
        }
        Locale::Zh => {
            if hours >= 24 {
                let days = hours / 24;
                let rem_h = hours % 24;
                format!("约 {days} 天 {rem_h} 小时后重置")
            } else if hours > 0 {
                format!("约 {hours} 小时 {mins} 分钟后重置")
            } else {
                format!("约 {} 分钟后重置", mins.max(1))
            }
        }
        Locale::Ru => {
            if hours >= 24 {
                let days = hours / 24;
                let rem_h = hours % 24;
                format!("Сброс примерно через {days} дн. {rem_h} ч")
            } else if hours > 0 {
                format!("Сброс примерно через {hours} ч {mins} мин")
            } else {
                format!("Сброс примерно через {} мин", mins.max(1))
            }
        }
    }
}

/// Guesses an optimistic attachment MIME type from the file extension.
pub(crate) fn guess_attachment_mime(path: &std::path::Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "pdf" => "application/pdf",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "txt" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "json" => "application/json",
        "csv" => "text/csv",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

/// Returns true if attachment metadata represents an image format.
pub(crate) fn is_attachment_image(att: &TurnAttachment) -> bool {
    if att.mime_type.to_ascii_lowercase().starts_with("image/") {
        return true;
    }
    if att.width > 0 && att.height > 0 {
        return true;
    }
    let lower_name = att.name.to_ascii_lowercase();
    lower_name.ends_with(".png")
        || lower_name.ends_with(".jpg")
        || lower_name.ends_with(".jpeg")
        || lower_name.ends_with(".webp")
        || lower_name.ends_with(".gif")
        || lower_name.ends_with(".bmp")
        || lower_name.ends_with(".avif")
        || lower_name.ends_with(".heic")
        || lower_name.ends_with(".heif")
        || att.url.contains("lh3.googleusercontent.com/")
}

/// Returns true if a Canvas artifact is an HTML document runnable directly in a browser.
pub(crate) fn is_html_artifact(art: &TurnArtifact) -> bool {
    let lang = art.language.trim();
    if lang.eq_ignore_ascii_case("html") || lang.eq_ignore_ascii_case("htm") {
        return true;
    }
    let trimmed = art.content.trim_start().as_bytes();
    trimmed
        .get(..14)
        .is_some_and(|h| h.eq_ignore_ascii_case(b"<!doctype html"))
        || trimmed
            .get(..5)
            .is_some_and(|h| h.eq_ignore_ascii_case(b"<html"))
}

/// Chunks a vector of UI elements into rows of at most the given count.
pub(crate) fn chunk_elements<'a>(items: Vec<Element<'a, Message>>, per_row: usize) -> Vec<Vec<Element<'a, Message>>> {
    let per_row = per_row.max(1);
    let mut rows = Vec::new();
    let mut cur = Vec::with_capacity(per_row);
    for item in items {
        cur.push(item);
        if cur.len() == per_row {
            rows.push(std::mem::replace(&mut cur, Vec::with_capacity(per_row)));
        }
    }
    if !cur.is_empty() {
        rows.push(cur);
    }
    rows
}

