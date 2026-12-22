#![allow(unused_imports)]
use super::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use iced::widget::{button, column, container, row, space, text, text_input, tooltip};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length};

use crate::i18n::t;
use crate::icons::Icon;
use crate::sidebar::group_subagents_into_folders;
use crate::theme::font_medium;
use crate::{App, Message, ghost_btn_style, truncate_single_line};


impl App {
    pub(crate) fn active_queue_key(&self) -> String {
        self.active_conv_id
            .clone()
            .unwrap_or_else(|| NEW_CONV_QUEUE_KEY.to_string())
    }

    pub(crate) fn has_active_subagents_for(&self, conv_id: &str) -> bool {
        if conv_id.is_empty() || conv_id == NEW_CONV_QUEUE_KEY {
            return false;
        }
        let all_refs: Vec<&crate::ipc::ConversationSummary> = self.conversations.iter().collect();
        let (_, children_by_parent, _) = group_subagents_into_folders(&all_refs);
        children_by_parent
            .get(conv_id)
            .is_some_and(|kids| {
                kids.iter()
                    .any(|kid| self.is_conv_summary_in_progress(kid) || kid.is_state_running())
            })
    }

    pub(crate) fn is_conv_busy(&self, conv_id: Option<&str>) -> bool {
        let Some(cid) = conv_id.filter(|s| !s.is_empty() && *s != NEW_CONV_QUEUE_KEY) else {
            return self.is_streaming;
        };
        if self.active_conv_id.as_deref() == Some(cid)
            && (self.is_streaming || self.has_bg_stream_for_active_conv())
        {
            return true;
        }
        if self.has_bg_stream_for_conv(cid) {
            return true;
        }
        if self
            .conversations
            .iter()
            .any(|c| c.conversation_id == cid && (self.is_conv_summary_in_progress(c) || c.is_state_running()))
        {
            return true;
        }
        self.has_active_subagents_for(cid)
    }

    pub(crate) fn can_auto_dispatch_queued(&self, conv_id: &str) -> bool {
        if conv_id.is_empty() || conv_id == NEW_CONV_QUEUE_KEY {
            return false;
        }
        if self.queued.items(conv_id).is_empty() {
            return false;
        }
        if self.pending_approval_convs.contains(conv_id) {
            return false;
        }
        if self
            .conversations
            .iter()
            .any(|c| c.conversation_id == conv_id && self.is_conv_needing_approval(c))
        {
            return false;
        }
        !self.is_conv_busy(Some(conv_id))
    }

    pub(crate) fn view_queued_panel(&self) -> Option<Element<'_, Message>> {
        let conv_key = self.active_queue_key();
        let items = self.queued.items(&conv_key);
        if items.is_empty() {
            return None;
        }

        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let danger = pal.danger;
        let is_collapsed = self.queued.collapsed.contains(&conv_key);

        let count_pill = container(
            text(items.len().to_string())
                .size(11.0)
                .font(font_medium())
                .color(text_primary),
        )
        .padding([1, 7])
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_chip)),
            border: Border {
                radius: 9.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });

        let running_bg = self.inspector.running_tasks_for(&conv_key);
        let subtitle_str = if !running_bg.is_empty() {
            let first_title = truncate_single_line(running_bg[0].display_title(), 54);
            if running_bg.len() == 1 {
                format!(
                    "{}: {}",
                    t(loc, "Waiting on 1 background task"),
                    first_title
                )
            } else {
                format!(
                    "{} {}: {}",
                    t(loc, "Waiting on background tasks"),
                    running_bg.len(),
                    first_title
                )
            }
        } else {
            t(loc, "Sends after agent finishes working").to_string()
        };

        let header_content: Element<'_, Message> = if is_collapsed {
            row![
                text(t(loc, "Queued Messages"))
                    .size(12.5)
                    .font(font_medium())
                    .color(text_primary),
                count_pill,
                text(truncate_single_line(&subtitle_str, 68))
                    .size(11.5)
                    .color(text_muted)
                    .width(Fill),
                Icon::ChevronUp.view(14.0, text_muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Fill)
            .into()
        } else {
            let subtitle_el = text(subtitle_str)
                .size(11.5)
                .color(text_muted)
                .wrapping(text::Wrapping::WordOrGlyph);
            let header_top = row![
                text(t(loc, "Queued Messages"))
                    .size(12.5)
                    .font(font_medium())
                    .color(text_primary),
                count_pill,
                space::horizontal(),
                Icon::ChevronDown.view(14.0, text_muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Fill);
            column![header_top, subtitle_el]
                .spacing(2)
                .width(Fill)
                .into()
        };

        let header_btn = button(header_content)
            .on_press(Message::ToggleQueuedPanel)
            .padding([6, 10])
            .width(Fill)
            .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 10.0));

        let mut panel_col = column![header_btn].spacing(4).width(Fill);

        if !is_collapsed {
            for item in items {
                let is_editing = self
                    .queued
                    .editing
                    .as_ref()
                    .is_some_and(|(ek, eid, _)| ek == &conv_key && *eid == item.id);

                if is_editing {
                    let draft = self
                        .queued
                        .editing
                        .as_ref()
                        .map(|(_, _, d)| d.as_str())
                        .unwrap_or("");
                    let edit_input = text_input(t(loc, "Ask Gemini"), draft)
                        .on_input(Message::EditQueuedChanged)
                        .on_submit(Message::SaveEditQueued)
                        .size(13.0)
                        .padding([5, 8])
                        .width(Fill)
                        .style(move |_, _| text_input::Style {
                            background: Background::Color(bg_chip),
                            border: Border {
                                radius: 8.0.into(),
                                width: 1.0,
                                color: accent,
                            },
                            icon: text_secondary,
                            placeholder: text_muted,
                            value: text_primary,
                            selection: bg_hover,
                        });
                    let save_btn = button(container(Icon::Check.view(13.5, accent)).center(Fill))
                        .on_press(Message::SaveEditQueued)
                        .padding(0)
                        .width(Length::Fixed(24.0))
                        .height(Length::Fixed(24.0))
                        .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 7.0));
                    let cancel_btn =
                        button(container(Icon::Close.view(12.5, text_secondary)).center(Fill))
                            .on_press(Message::CancelEditQueued)
                            .padding(0)
                            .width(Length::Fixed(24.0))
                            .height(Length::Fixed(24.0))
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, text_secondary, 7.0)
                            });
                    panel_col = panel_col.push(
                        container(
                            row![edit_input, save_btn, cancel_btn]
                                .spacing(4)
                                .align_y(Alignment::Center)
                                .width(Fill),
                        )
                        .padding([2, 10]),
                    );
                } else {
                    let mut preview = if !item.raw_text.trim().is_empty() {
                        truncate_single_line(item.raw_text.trim(), 160)
                    } else if let Some(ref q) = item.reply_quote {
                        format!("↳ {}", truncate_single_line(q.trim(), 140))
                    } else {
                        t(loc, "File").to_string()
                    };
                    if !item.file_paths.is_empty() {
                        preview.push_str(&format!("  [+{}]", item.file_paths.len()));
                    }

                    let tip_bg = bg_composer;
                    let make_icon_btn = |icon: Icon,
                                         color: Color,
                                         tip: &'static str,
                                         msg: Message|
                     -> Element<'_, Message> {
                        let btn = button(container(icon.view(13.5, color)).center(Fill))
                            .on_press(msg)
                            .padding(0)
                            .width(Length::Fixed(24.0))
                            .height(Length::Fixed(24.0))
                            .style(move |_, status| ghost_btn_style(status, bg_hover, color, 7.0));
                        tooltip(
                            btn,
                            container(text(t(loc, tip)).size(11.0).color(text_secondary))
                                .padding([3, 7])
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(tip_bg)),
                                    border: Border {
                                        radius: 6.0.into(),
                                        width: 1.0,
                                        color: border_subtle,
                                    },
                                    ..container::Style::default()
                                }),
                            tooltip::Position::Top,
                        )
                        .into()
                    };

                    let send_now_btn = make_icon_btn(
                        Icon::ArrowRight,
                        text_secondary,
                        "Send now",
                        Message::SendQueuedNow(conv_key.clone(), item.id),
                    );
                    let edit_btn = make_icon_btn(
                        Icon::Edit,
                        text_secondary,
                        "Edit",
                        Message::StartEditQueued(conv_key.clone(), item.id),
                    );
                    let del_btn = make_icon_btn(
                        Icon::Trash,
                        Color { a: 0.85, ..danger },
                        "Delete",
                        Message::DeleteQueued(conv_key.clone(), item.id),
                    );

                    panel_col = panel_col.push(
                        container(
                            row![
                                text(preview)
                                    .size(13.0)
                                    .color(text_primary)
                                    .width(Fill),
                                send_now_btn,
                                edit_btn,
                                del_btn,
                            ]
                            .spacing(4)
                            .align_y(Alignment::Center)
                            .width(Fill),
                        )
                        .padding([2, 10]),
                    );
                }
            }
        }

        Some(
            container(panel_col)
                .padding([4, 4])
                .width(Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg_composer)),
                    border: Border {
                        radius: 16.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    ..container::Style::default()
                })
                .into(),
        )
    }
}
