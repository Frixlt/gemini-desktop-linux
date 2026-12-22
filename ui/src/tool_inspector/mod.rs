#![allow(unused_imports)]
use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Background, Border, Color, Element, Fill};

use crate::i18n::{Locale, t};
use crate::icons::Icon;
use crate::ipc::RemoteToolActivity;
use crate::theme::{AppTheme, font_medium};
use crate::{Message, ghost_btn_style, truncate_single_line};


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;

#[inline]
pub(super) fn font_mono() -> iced::Font {
    iced::Font::MONOSPACE
}
/// Lossless field-wise merge for live SSE tool activity updates.
/// Never overwrites previously enriched non-empty fields with empty values from sparser chunks.
pub(crate) fn merge_tool_activity(existing: &mut RemoteToolActivity, incoming: &RemoteToolActivity) {
    macro_rules! keep_non_empty {
        ($field:ident) => {
            if !incoming.$field.is_empty() {
                existing.$field = incoming.$field.clone();
            }
        };
    }
    keep_non_empty!(id);
    keep_non_empty!(name);
    keep_non_empty!(action);
    keep_non_empty!(summary);
    keep_non_empty!(explanation);
    keep_non_empty!(namespace);
    if !incoming.tool_name.is_empty()
        && (existing.tool_name.is_empty()
            || existing.tool_name == "execute_mcp"
            || incoming.tool_name != "execute_mcp")
    {
        existing.tool_name = incoming.tool_name.clone();
    }
    keep_non_empty!(command);
    keep_non_empty!(output);
    keep_non_empty!(detail);
    if incoming.duration_ms > 0 {
        existing.duration_ms = incoming.duration_ms;
    }
    if incoming.failed {
        existing.failed = true;
    }
    if !incoming.viewed_images.is_empty() {
        existing.viewed_images = incoming.viewed_images.clone();
    }
    if !incoming.search_results.is_empty() {
        existing.search_results = incoming.search_results.clone();
    }
    let has_execution_evidence = existing.duration_ms > 0
        || !existing.output.is_empty()
        || !existing.command.is_empty()
        || !existing.viewed_images.is_empty()
        || (!incoming.policy_blocked
            && (!incoming.tool_name.is_empty() || !incoming.detail.is_empty()));
    if has_execution_evidence {
        existing.policy_blocked = false;
    } else if incoming.policy_blocked {
        existing.policy_blocked = true;
    }
}
pub(crate) fn is_mcp_tool(act: &RemoteToolActivity) -> bool {
    let tn = act.tool_name.trim().to_ascii_lowercase();
    let name_l = act.name.trim().to_ascii_lowercase();
    let ns_l = act.namespace.trim().to_ascii_lowercase();
    tn == "execute_mcp"
        || tn.starts_with("gemini_remote_")
        || tn.starts_with("swarm_")
        || tn.starts_with("git_")
        || tn.starts_with("obsidian_")
        || tn.contains("__")
        || tn.contains('/')
        || ns_l == "mcp"
        || name_l.contains("mcp")
}
pub(crate) fn is_file_edit_tool(act: &RemoteToolActivity) -> bool {
    let tn = act.tool_name.trim().to_ascii_lowercase();
    let name_l = act.name.trim().to_ascii_lowercase();
    matches!(
        tn.as_str(),
        "replace_file_content"
            | "multi_replace_file_content"
            | "write_to_file"
            | "write_file"
            | "edit_file"
    ) || name_l.contains("replacing file")
        || name_l.contains("writing file")
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct McpDisplayInfo {
    pub server: String,
    pub tool: String,
    pub headline: String,
    pub meta_fields: Vec<(String, String)>,
    pub prompt: Option<String>,
    pub raw_args_json: Option<String>,
}
pub(crate) fn parse_mcp_display(act: &RemoteToolActivity) -> Option<McpDisplayInfo> {
    if !is_mcp_tool(act) {
        return None;
    }
    let mut server = String::new();
    let mut tool = String::new();
    let mut meta_fields: Vec<(String, String)> = Vec::new();
    let mut prompt: Option<String> = None;
    let mut raw_args_json: Option<String> = None;

    let cmd = act.command.trim();
    if cmd.starts_with('{')
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(cmd)
        && let Some(obj) = val.as_object()
    {
        if let Some(s) = obj
            .get("server")
            .or_else(|| obj.get("ServerName"))
            .and_then(|v| v.as_str())
        {
            server = s.trim().to_string();
        }
        if let Some(tname) = obj
            .get("tool")
            .or_else(|| obj.get("ToolName"))
            .and_then(|v| v.as_str())
        {
            tool = tname.trim().to_string();
        }
        let args_obj = obj
            .get("arguments")
            .or_else(|| obj.get("Arguments"))
            .and_then(|v| v.as_object())
            .unwrap_or(obj);

        for (key, label) in [
            ("swarm_id", "Swarm"),
            ("agent_name", "Agent"),
            ("profile", "Profile"),
            ("role", "Role"),
            ("channel", "Channel"),
            ("goal_title", "Goal"),
            ("job_id", "Job ID"),
            ("conversation_id", "Conversation"),
            ("model", "Model"),
            ("thinking_level", "Thinking"),
            ("working_directory", "Directory"),
            ("wait_seconds", "Wait"),
            ("repo_path", "Repo"),
            ("branch", "Branch"),
            ("note_path", "Note"),
            ("query", "Query"),
            ("text", "Message"),
            ("reason", "Reason"),
        ] {
            if let Some(v) = args_obj.get(key) {
                let s = match v {
                    serde_json::Value::String(s) => s.trim().to_string(),
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::Bool(b) => b.to_string(),
                    _ => String::new(),
                };
                if !s.is_empty() {
                    meta_fields.push((label.to_string(), s));
                }
            }
        }
        if let Some(p) = args_obj.get("prompt").and_then(|v| v.as_str()) {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                prompt = Some(trimmed.to_string());
            }
        }
        if prompt.is_none()
            && meta_fields.is_empty()
            && let Ok(pretty) = serde_json::to_string_pretty(&val)
        {
            raw_args_json = Some(pretty);
        }
    }

    if tool.is_empty() {
        let tn = act.tool_name.trim();
        if let Some((s, tname)) = tn.split_once('/') {
            if server.is_empty() {
                server = s.trim().to_string();
            }
            tool = tname.trim().to_string();
        } else if let Some((s, tname)) = tn.split_once("__") {
            if server.is_empty() {
                server = s.trim().to_string();
            }
            tool = tname.trim().to_string();
        } else if !tn.is_empty() && tn != "execute_mcp" {
            tool = tn.to_string();
            if server.is_empty() {
                if tn.starts_with("gemini_remote_") || tn.starts_with("swarm_") {
                    server = "local-subagent".to_string();
                } else if tn.starts_with("git_") {
                    server = "git".to_string();
                } else if tn.starts_with("obsidian_") {
                    server = "obsidian".to_string();
                }
            }
        }
    }

    let headline = if !server.is_empty() && !tool.is_empty() {
        format!("{server}/{tool}")
    } else if !tool.is_empty() {
        tool.clone()
    } else if !act.detail.trim().is_empty() {
        truncate_single_line(act.detail.trim(), 56)
    } else if !act.explanation.trim().is_empty() {
        truncate_single_line(act.explanation.trim(), 56)
    } else if !act.summary.trim().is_empty() {
        truncate_single_line(act.summary.trim(), 56)
    } else if !act.action.trim().is_empty() {
        truncate_single_line(act.action.trim(), 56)
    } else {
        String::new()
    };

    Some(McpDisplayInfo {
        server,
        tool,
        headline,
        meta_fields,
        prompt,
        raw_args_json,
    })
}
pub(crate) fn extract_edit_target_file(act: &RemoteToolActivity) -> Option<String> {
    if !is_file_edit_tool(act) {
        return None;
    }
    let first_line = act.command.lines().next().unwrap_or("").trim();
    for prefix in [
        "replace_file_content ",
        "multi_replace_file_content ",
        "write_to_file ",
        "write_file ",
        "edit_file ",
    ] {
        if let Some(rest) = first_line.strip_prefix(prefix) {
            let path = rest.split(" (").next().unwrap_or(rest).trim();
            if !path.is_empty() {
                return Some(path.to_string());
            }
        }
    }
    None
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiffLineKind {
    Header,
    Removed,
    Added,
    Context,
}
pub(crate) fn classify_diff_line(line: &str) -> DiffLineKind {
    if line.starts_with("@@") || line.starts_with("---") || line.starts_with("+++") {
        DiffLineKind::Header
    } else if line.starts_with('-') {
        DiffLineKind::Removed
    } else if line.starts_with('+') {
        DiffLineKind::Added
    } else {
        DiffLineKind::Context
    }
}
pub(crate) fn looks_like_diff(text_str: &str) -> bool {
    let mut has_diff_marker = false;
    for line in text_str.lines().take(40) {
        if line.starts_with("@@ ") || line.starts_with("- ") || line.starts_with("+ ") {
            has_diff_marker = true;
            break;
        }
        if (line.starts_with('-') && !line.starts_with("---"))
            || (line.starts_with('+') && !line.starts_with("+++"))
        {
            has_diff_marker = true;
            break;
        }
    }
    has_diff_marker
}
pub(crate) fn view_diff_block<'a>(
    diff_text: &'a str,
    pal: &'a AppTheme,
    loc: Locale,
) -> Element<'a, Message> {
    let mut lines_col = column![].spacing(1).width(Fill);
    let max_lines = 120usize;
    let total_lines = diff_text.lines().count();
    let is_light = !pal.is_dark;
    for line in diff_text.lines().take(max_lines) {
        let kind = classify_diff_line(line);
        let (bg, fg) = match kind {
            DiffLineKind::Header => (
                Some(Color::from_rgba(pal.accent.r, pal.accent.g, pal.accent.b, 0.12)),
                if is_light {
                    Color::from_rgb(0.08, 0.32, 0.68)
                } else {
                    pal.accent
                },
            ),
            DiffLineKind::Removed => (
                Some(Color::from_rgba(pal.danger.r, pal.danger.g, pal.danger.b, 0.14)),
                if is_light {
                    Color::from_rgb(0.68, 0.12, 0.12)
                } else {
                    pal.danger
                },
            ),
            DiffLineKind::Added => (
                Some(Color::from_rgba(pal.success.r, pal.success.g, pal.success.b, 0.14)),
                if is_light {
                    Color::from_rgb(0.08, 0.48, 0.22)
                } else {
                    pal.success
                },
            ),
            DiffLineKind::Context => (None, pal.text_primary),
        };
        let row_line = container(
            text(line)
                .size(11.5)
                .font(font_mono())
                .color(fg)
                .wrapping(text::Wrapping::WordOrGlyph),
        )
        .padding([1, 6])
        .width(Fill)
        .style(move |_| container::Style {
            background: bg.map(Background::Color),
            ..container::Style::default()
        });
        lines_col = lines_col.push(row_line);
    }
    if total_lines > max_lines {
        let extra = total_lines - max_lines;
        let more_label = match loc {
            Locale::Ru => format!("… ещё +{extra} строк"),
            _ => format!("… +{extra} lines"),
        };
        lines_col = lines_col.push(text(more_label).size(11.0).color(pal.text_muted));
    }
    let bg_code = pal.bg_code;
    let border_subtle = pal.border_subtle;
    container(lines_col)
        .padding([6, 4])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_code)),
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: border_subtle,
            },
            ..container::Style::default()
        })
        .into()
}
