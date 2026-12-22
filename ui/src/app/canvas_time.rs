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

pub(crate) fn resolve_canvas_temp_dir_from(
    runtime_dir: Option<&str>,
    cache_home: Option<&str>,
    temp_dir: &std::path::Path,
    uid: u32,
) -> PathBuf {
    if let Some(dir) = runtime_dir.filter(|s| !s.is_empty()) {
        return PathBuf::from(dir).join("gemini-ui-canvas");
    }
    if let Some(dir) = cache_home.filter(|s| !s.is_empty()) {
        return PathBuf::from(dir).join("gemini-ui-canvas");
    }
    temp_dir
        .join(format!("gemini-ui-{uid}"))
        .join("gemini-ui-canvas")
}

pub(crate) fn ensure_private_canvas_dir(dir: &std::path::Path) -> Result<(), String> {
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    if let Some(parent) = dir.parent()
        && parent
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("gemini-ui-"))
    {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            let pmeta = fs::symlink_metadata(parent).map_err(|e| e.to_string())?;
            if pmeta.file_type().is_symlink() || !pmeta.is_dir() {
                return Err("Canvas temp parent path is not a safe directory".into());
            }
            if pmeta.uid() != capture::current_uid() {
                return Err("Canvas temp parent directory owner does not match the current user".into());
            }
            fs::set_permissions(parent, fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
    }

    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let meta = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err("Canvas temp path is not a safe directory".into());
    }
    #[cfg(unix)]
    {
        if meta.uid() != capture::current_uid() {
            return Err("Canvas temp directory owner does not match the current user".into());
        }
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn write_canvas_html_file(
    dir: &std::path::Path,
    title: &str,
    content: &str,
) -> Result<PathBuf, String> {
    use std::fs;
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    ensure_private_canvas_dir(dir)?;

    // Automatically clean up temporary HTML files older than 24 hours.
    if let Ok(entries) = fs::read_dir(dir) {
        let now = std::time::SystemTime::now();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("html")
                && let Ok(meta) = entry.metadata()
                && let Ok(modified) = meta.modified()
                && now
                    .duration_since(modified)
                    .map(|d| d.as_secs() > 86_400)
                    .unwrap_or(false)
            {
                let _ = fs::remove_file(p);
            }
        }
    }

    let slug: String = title
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(36)
        .collect();
    let safe_slug = if slug.trim_matches('_').is_empty() {
        "canvas".to_string()
    } else {
        slug
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = dir.join(format!("{safe_slug}_{}_{nanos}.html", std::process::id()));

    let mut opts = fs::OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut file = opts.open(&path).map_err(|e| e.to_string())?;
    file.write_all(content.as_bytes())
        .map_err(|e| e.to_string())?;
    #[cfg(unix)]
    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    Ok(path)
}

/// Saves a Canvas HTML artifact to a user-owned temp directory and opens it in the default browser.
pub(crate) fn write_and_open_canvas_html(title: &str, content: &str) -> Result<PathBuf, String> {
    let runtime_dir = std::env::var("XDG_RUNTIME_DIR").ok();
    let cache_home = std::env::var("XDG_CACHE_HOME").ok();
    let dir = resolve_canvas_temp_dir_from(
        runtime_dir.as_deref(),
        cache_home.as_deref(),
        &std::env::temp_dir(),
        capture::current_uid(),
    );
    let path = write_canvas_html_file(&dir, title, content)?;
    spawn_xdg_open(&path)?;
    Ok(path)
}

/// Queries the system local timezone UTC offset (seconds) once at startup.
pub(crate) fn detect_local_tz_offset_secs() -> i64 {
    std::process::Command::new("date")
        .arg("+%z")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|s| parse_tz_offset_hhmm(s.trim()))
        .unwrap_or(0)
}

pub(crate) fn parse_tz_offset_hhmm(s: &str) -> Option<i64> {
    if !s.is_ascii() || s.len() != 5 {
        return None;
    }
    let sign = match s.as_bytes()[0] {
        b'+' => 1i64,
        b'-' => -1i64,
        _ => return None,
    };
    let hours: i64 = s[1..3].parse().ok()?;
    let mins: i64 = s[3..5].parse().ok()?;
    if hours > 14 || mins >= 60 {
        return None;
    }
    Some(sign * (hours * 3600 + mins * 60))
}

pub(crate) fn local_day_number(unix_secs: i64, tz_offset_secs: i64) -> i64 {
    (unix_secs + tz_offset_secs).div_euclid(86_400)
}

/// Converts Unix days (1970-01-01 = 0) to Gregorian `(year, month, day)` using Howard Hinnant's algorithm.
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = y + i64::from(m <= 2);
    (year, m, d)
}

/// Formats a conversation turn timestamp into a date/time label for the current locale and local timezone.
pub(crate) fn format_turn_timestamp(unix_secs: i64, tz_offset_secs: i64, loc: Locale) -> String {
    let local = unix_secs + tz_offset_secs;
    let day = local.div_euclid(86_400);
    let sec_of_day = local.rem_euclid(86_400);
    let hour24 = (sec_of_day / 3600) as u32;
    let minute = ((sec_of_day % 3600) / 60) as u32;
    let (year, month, dom) = civil_from_days(day);

    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(unix_secs);
    let today_day = local_day_number(now_unix, tz_offset_secs);
    let (now_year, _, _) = civil_from_days(today_day);

    match loc {
        Locale::En => {
            const MONTHS: [&str; 12] = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            let (ampm, h12) = if hour24 == 0 {
                ("AM", 12)
            } else if hour24 < 12 {
                ("AM", hour24)
            } else if hour24 == 12 {
                ("PM", 12)
            } else {
                ("PM", hour24 - 12)
            };
            let date_part = if day == today_day {
                "Today".to_string()
            } else if day + 1 == today_day {
                "Yesterday".to_string()
            } else {
                let mon = MONTHS[(month.saturating_sub(1) as usize).min(11)];
                if year == now_year {
                    format!("{mon} {dom}")
                } else {
                    format!("{mon} {dom}, {year}")
                }
            };
            format!("{date_part} · {h12}:{minute:02} {ampm}")
        }
        Locale::Ko => {
            let (ampm, h12) = if hour24 == 0 {
                (crate::i18n::t(Locale::Ko, "AM"), 12)
            } else if hour24 < 12 {
                (crate::i18n::t(Locale::Ko, "AM"), hour24)
            } else if hour24 == 12 {
                (crate::i18n::t(Locale::Ko, "PM"), 12)
            } else {
                (crate::i18n::t(Locale::Ko, "PM"), hour24 - 12)
            };
            let date_part = if day == today_day {
                crate::i18n::t(Locale::Ko, "Today").to_string()
            } else if day + 1 == today_day {
                crate::i18n::t(Locale::Ko, "Yesterday").to_string()
            } else if year == now_year {
                crate::i18n::ko_fmt2("month_day", &month.to_string(), &dom.to_string())
            } else {
                crate::i18n::ko_fmt3("year_month_day", &year.to_string(), &month.to_string(), &dom.to_string())
            };
            format!("{date_part} · {ampm} {h12}:{minute:02}")
        }
        Locale::Ja => {
            let (ampm, h12) = if hour24 == 0 {
                ("午前", 12)
            } else if hour24 < 12 {
                ("午前", hour24)
            } else if hour24 == 12 {
                ("午後", 12)
            } else {
                ("午後", hour24 - 12)
            };
            let date_part = if day == today_day {
                "今日".to_string()
            } else if day + 1 == today_day {
                "昨日".to_string()
            } else if year == now_year {
                format!("{month}月{dom}日")
            } else {
                format!("{year}年{month}月{dom}日")
            };
            format!("{date_part} · {ampm} {h12}:{minute:02}")
        }
        Locale::Zh => {
            let (ampm, h12) = if hour24 == 0 {
                ("上午", 12)
            } else if hour24 < 12 {
                ("上午", hour24)
            } else if hour24 == 12 {
                ("下午", 12)
            } else {
                ("下午", hour24 - 12)
            };
            let date_part = if day == today_day {
                "今天".to_string()
            } else if day + 1 == today_day {
                "昨天".to_string()
            } else if year == now_year {
                format!("{month}月{dom}日")
            } else {
                format!("{year}年{month}月{dom}日")
            };
            format!("{date_part} · {ampm} {h12}:{minute:02}")
        }
        Locale::Ru => {
            const MONTHS: [&str; 12] = [
                "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
            ];
            let date_part = if day == today_day {
                "Сегодня".to_string()
            } else if day + 1 == today_day {
                "Вчера".to_string()
            } else {
                let mon = MONTHS[(month.saturating_sub(1) as usize).min(11)];
                if year == now_year {
                    format!("{dom} {mon}")
                } else {
                    format!("{dom} {mon} {year}")
                }
            };
            format!("{date_part} · {hour24:02}:{minute:02}")
        }
    }
}
