#![allow(unused_imports)]
use super::*;
use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Background, Border, Color, Element, Fill};

use crate::i18n::{Locale, t};
use crate::icons::Icon;
use crate::ipc::RemoteToolActivity;
use crate::theme::{AppTheme, font_medium};
use crate::{Message, ghost_btn_style, truncate_single_line};


pub(crate) fn view_mcp_structured_request<'a>(
    info: &McpDisplayInfo,
    pal: &'a AppTheme,
    loc: Locale,
) -> Element<'a, Message> {
    let mut req_col = column![].spacing(5).width(Fill);
    if !info.meta_fields.is_empty() {
        let mut meta_col = column![].spacing(2).width(Fill);
        for (k, v) in &info.meta_fields {
            meta_col = meta_col.push(
                row![
                    text(format!("{}:", t(loc, k)))
                        .size(11.5)
                        .font(font_medium())
                        .color(pal.text_muted),
                    text(truncate_single_line(v, 140))
                        .size(11.5)
                        .font(font_mono())
                        .color(pal.text_primary)
                        .wrapping(text::Wrapping::WordOrGlyph)
                        .width(Fill),
                ]
                .spacing(6)
                .align_y(Alignment::Start)
                .width(Fill),
            );
        }
        req_col = req_col.push(meta_col);
    }
    if let Some(ref prompt_text) = info.prompt {
        let copy_prompt = prompt_text.clone();
        let bg_hover = pal.bg_hover;
        let text_secondary = pal.text_secondary;
        let bg_code = pal.bg_code;
        let border_subtle = pal.border_subtle;
        let preview = if prompt_text.chars().count() > 2400 {
            let cut: String = prompt_text.chars().take(2400).collect();
            format!("{cut}…")
        } else {
            prompt_text.clone()
        };
        let prompt_hdr = row![
            text(match loc {
                Locale::Ru => "Передано субагенту (prompt)",
                _ => "Sent to subagent (prompt)",
            })
            .size(11.5)
            .font(font_medium())
            .color(pal.text_muted),
            space::horizontal(),
            button(Icon::Copy.view(12.0, text_secondary))
                .on_press(Message::CopyText(copy_prompt))
                .padding([2, 4])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_secondary, 5.0)),
        ]
        .align_y(Alignment::Center)
        .width(Fill);
        let prompt_box = container(
            text(preview)
                .size(11.5)
                .font(font_mono())
                .color(pal.text_primary)
                .wrapping(text::Wrapping::WordOrGlyph),
        )
        .padding([6, 8])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_code)),
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: border_subtle,
            },
            ..container::Style::default()
        });
        req_col = req_col.push(prompt_hdr).push(prompt_box);
    } else if let Some(ref raw) = info.raw_args_json {
        let bg_code = pal.bg_code;
        let border_subtle = pal.border_subtle;
        let preview = if raw.chars().count() > 1800 {
            let cut: String = raw.chars().take(1800).collect();
            format!("{cut}…")
        } else {
            raw.clone()
        };
        req_col = req_col.push(
            container(
                text(preview)
                    .size(11.5)
                    .font(font_mono())
                    .color(pal.text_primary)
                    .wrapping(text::Wrapping::WordOrGlyph),
            )
            .padding([6, 8])
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_code)),
                border: Border {
                    radius: 8.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..container::Style::default()
            }),
        );
    }
    container(req_col).padding([2, 0]).width(Fill).into()
}
pub(crate) fn format_mcp_output_preview(raw_output: &str, loc: Locale) -> (Option<String>, String) {
    let trimmed = raw_output.trim();
    if trimmed.starts_with('{')
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
        && let Some(obj) = val.as_object()
    {
        let mut parts: Vec<String> = Vec::new();
        if let Some(st) = obj.get("status").and_then(|v| v.as_str()) {
            parts.push(format!("status={st}"));
        }
        if let Some(jid) = obj.get("job_id").and_then(|v| v.as_str()) {
            parts.push(format!("job_id={jid}"));
        }
        if let Some(cid) = obj.get("conversation_id").and_then(|v| v.as_str()) {
            parts.push(format!("conv={cid}"));
        }
        if let Some(st_txt) = obj.get("status_text").and_then(|v| v.as_str())
            && !st_txt.trim().is_empty()
        {
            parts.push(truncate_single_line(st_txt.trim(), 90));
        }
        let body = obj
            .get("response")
            .or_else(|| obj.get("text"))
            .or_else(|| obj.get("message"))
            .or_else(|| obj.get("error"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                serde_json::to_string_pretty(&val).unwrap_or_else(|_| trimmed.to_string())
            });
        let hdr = if parts.is_empty() {
            Some(
                match loc {
                    Locale::Ru => "Ответ MCP / субагента",
                    _ => "MCP / subagent response",
                }
                .to_string(),
            )
        } else {
            Some(parts.join(" · "))
        };
        return (hdr, body);
    }
    (Some(t(loc, "Result").to_string()), trimmed.to_string())
}
