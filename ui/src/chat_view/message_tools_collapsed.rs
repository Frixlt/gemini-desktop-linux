#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_tools_collapsed<'a>(
        &'a self,
        mut content: iced::widget::Column<'a, Message>,
        idx: usize,
        _msg: &'a ChatMessage,
        visible_tools: &[(usize, &'a crate::ipc::RemoteToolActivity)],
        viewed_images_total: usize,
        live_tool_running: bool,
        has_policy_blocked: bool,
        show_status_text: bool,
        effective_duration_ms: i64,
        summary_label: &str,
        current_activity: Option<&str>,
        is_streaming_here: bool,
    ) -> iced::widget::Column<'a, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let bg_thought = pal.bg_thought;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let success = pal.success;
        let warning = pal.warning;
        let warn_bg = Color::from_rgba(warning.r, warning.g, warning.b, 0.14);
        let warn_border = Color::from_rgba(warning.r, warning.g, warning.b, 0.45);
                        let flag_fg = if !pal.is_dark {
                            Color::from_rgb(0.60, 0.30, 0.0)
                        } else {
                            warning
                        };
                        let status_icon: Element<'_, Message> = if has_policy_blocked {
                            Icon::Flag.view(13.0, flag_fg).into()
                        } else if live_tool_running || is_streaming_here {
                            container(space::horizontal())
                                .width(Length::Fixed(7.0))
                                .height(Length::Fixed(7.0))
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(accent)),
                                    border: Border {
                                        radius: 4.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                })
                                .into()
                        } else if visible_tools.is_empty() && effective_duration_ms >= 1000 {
                            Icon::Clock.view(13.0, text_muted).into()
                        } else {
                            Icon::Check.view(13.0, success).into()
                        };
                        let warn_fg = if !pal.is_dark {
                            Color::from_rgb(0.60, 0.30, 0.0)
                        } else {
                            warning
                        };
                        let mut toggle_inner = row![
                            status_icon,
                            text(if !visible_tools.is_empty()
                                && let Some(cur) = current_activity
                            {
                                format!("{summary_label} · {}", truncate_single_line(cur, 44))
                            } else {
                                summary_label.to_string()
                            })
                            .size(12.0)
                            .font(font_medium())
                            .color(if has_policy_blocked {
                                warn_fg
                            } else if live_tool_running || is_streaming_here {
                                text_primary
                            } else {
                                text_secondary
                            })
                            .wrapping(text::Wrapping::WordOrGlyph),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center);
                        if viewed_images_total > 0 {
                            toggle_inner = toggle_inner.push(
                                row![
                                    Icon::Image.view(12.5, accent),
                                    text(format!(
                                        "{}: {}",
                                        t(loc, "Viewed images"),
                                        viewed_images_total
                                    ))
                                    .size(11.5)
                                    .color(text_secondary),
                                ]
                                .spacing(4)
                                .align_y(Alignment::Center),
                            );
                        }
                        if !visible_tools.is_empty() || show_status_text || live_tool_running {
                            toggle_inner =
                                toggle_inner.push(Icon::ChevronDown.view(13.5, text_muted));
                        }
                        let toggle_content: Element<'_, Message> = if has_policy_blocked {
                            let policy_pill = container(
                                text(t(loc, "Blocked by server policy · Not received on PC"))
                                    .size(11.0)
                                    .font(font_medium())
                                    .color(warn_fg),
                            )
                            .padding([2, 7])
                            .style(move |_| container::Style {
                                background: Some(Background::Color(warn_bg)),
                                border: Border {
                                    radius: 8.0.into(),
                                    width: 1.0,
                                    color: warn_border,
                                },
                                ..container::Style::default()
                            });
                            column![toggle_inner, policy_pill].spacing(5).into()
                        } else {
                            toggle_inner.into()
                        };
                        let can_expand =
                            !visible_tools.is_empty() || show_status_text || live_tool_running;
                        let toggle_row = button(toggle_content)
                            .on_press_maybe(can_expand.then_some(Message::ToggleMessageTools(idx)))
                            .padding([5, 11])
                            .style(move |_, status| {
                                let hovered = can_expand && matches!(status, button::Status::Hovered);
                                button::Style {
                                    background: Some(Background::Color(if hovered {
                                        bg_hover
                                    } else {
                                        bg_thought
                                    })),
                                    text_color: text_secondary,
                                    border: Border {
                                        radius: 11.0.into(),
                                        width: 1.0,
                                        color: if has_policy_blocked {
                                            warn_border
                                        } else {
                                            border_subtle
                                        },
                                    },
                                    ..button::Style::default()
                                }
                            });
                        content = content.push(toggle_row);
                        // Keep currently executing tool/task visibly surfaced below the collapsed
                        // completed-tools summary; it rolls into the summary once finished.
                        if live_tool_running
                            && let Some(cur) = current_activity
                            && !cur.trim().is_empty()
                        {
                            let running_bg_id = self
                                .active_conv_id
                                .as_deref()
                                .and_then(|cid| self.inspector.running_tasks_for(cid).first().map(|tk| tk.id.clone()));
                            let click_msg = if let Some(tid) = running_bg_id {
                                Message::OpenInspectorTask(tid)
                            } else {
                                Message::ToggleMessageTools(idx)
                            };
                            let active_row = button(
                                row![
                                    Icon::Progress.view(13.0, accent),
                                    text(truncate_single_line(cur.trim(), 78))
                                        .size(12.5)
                                        .font(font_medium())
                                        .color(text_primary)
                                        .width(Fill),
                                    Icon::ChevronRight.view(13.5, text_muted),
                                ]
                                .spacing(7)
                                .align_y(Alignment::Center)
                                .width(Fill),
                            )
                            .on_press(click_msg)
                            .padding([6, 11])
                            .width(Fill)
                            .style(move |_, status| {
                                let hovered = matches!(status, button::Status::Hovered);
                                button::Style {
                                    background: Some(Background::Color(if hovered {
                                        bg_hover
                                    } else {
                                        bg_thought
                                    })),
                                    text_color: text_primary,
                                    border: Border {
                                        radius: 10.0.into(),
                                        width: 1.0,
                                        color: border_subtle,
                                    },
                                    ..button::Style::default()
                                }
                            });
                            content = content.push(active_row);
                        }
                        if has_policy_blocked {
                            content = content.push(
                                text(t(
                                    loc,
                                    "Try retrying without raw screenshot text, or specify the target file path and contents explicitly.",
                                ))
                                .size(11.5)
                                .color(text_secondary)
                                .wrapping(text::Wrapping::WordOrGlyph),
                            );
                        }
        content
    }
}
