#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_tools_expanded<'a>(
        &'a self,
        mut content: iced::widget::Column<'a, Message>,
        idx: usize,
        msg: &'a ChatMessage,
        visible_tools: &[(usize, &'a crate::ipc::RemoteToolActivity)],
        viewed_images_total: usize,
        live_tool_running: bool,
        has_policy_blocked: bool,
        show_status_text: bool,
        summary_label: String,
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
        let error_color = pal.danger;
        let warn_bg = Color::from_rgba(warning.r, warning.g, warning.b, 0.14);
        let warn_border = Color::from_rgba(warning.r, warning.g, warning.b, 0.45);
                        let mut activity_col = column![].spacing(6).width(Fill);
                        let warn_fg_hdr = if !pal.is_dark {
                            Color::from_rgb(0.60, 0.30, 0.0)
                        } else {
                            warning
                        };
                        let status_icon: Element<'_, Message> = if has_policy_blocked {
                            Icon::Flag.view(13.0, warn_fg_hdr).into()
                        } else if live_tool_running {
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
                        } else {
                            Icon::Check.view(13.0, success).into()
                        };
                        let mut header_row = row![
                            status_icon,
                            text(summary_label)
                                .size(12.0)
                                .font(font_medium())
                                .color(if has_policy_blocked {
                                    warn_fg_hdr
                                } else {
                                    text_secondary
                                }),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center)
                        .width(Fill);
                        if viewed_images_total > 0 {
                            header_row = header_row.push(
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
                        header_row = header_row
                            .push(space::horizontal())
                            .push(text(t(loc, "Hide tool activity")).size(11.5).color(text_muted))
                            .push(Icon::ChevronUp.view(13.5, text_muted));
                        let collapse_btn = button(header_row)
                            .on_press(Message::ToggleMessageTools(idx))
                            .padding([2, 4])
                            .width(Fill)
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, text_secondary, 8.0)
                            });
                        activity_col = activity_col.push(collapse_btn);
                        if live_tool_running {
                            let args_part = if !self.remote_status.current_tool_args.is_empty() {
                                format!(
                                    " ({})",
                                    truncate_single_line(&self.remote_status.current_tool_args, 56)
                                )
                            } else {
                                String::new()
                            };
                            activity_col = activity_col.push(
                                row![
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
                                        }),
                                    text(match loc {
                                        crate::i18n::Locale::Ko => format!("{}{}", crate::i18n::ko_fmt1("running", &self.remote_status.current_tool), args_part),
                                        crate::i18n::Locale::En => format!(
                                            "Running: {}{}",
                                            self.remote_status.current_tool, args_part
                                        ),
                                        crate::i18n::Locale::Ja => format!(
                                            "実行中: {}{}",
                                            self.remote_status.current_tool, args_part
                                        ),
                                        crate::i18n::Locale::Zh => format!(
                                            "运行中: {}{}",
                                            self.remote_status.current_tool, args_part
                                        ),
                                        crate::i18n::Locale::Ru => format!(
                                            "Выполняется: {}{}",
                                            self.remote_status.current_tool, args_part
                                        ),
                                    })
                                    .size(12.5)
                                    .font(font_medium())
                                    .color(accent),
                                ]
                                .spacing(7)
                                .align_y(Alignment::Center),
                            );
                        }
                        for &(tool_idx, act) in visible_tools {
                            let name_lower = act.name.to_ascii_lowercase();
                            let tool_lower = act.tool_name.to_ascii_lowercase();
                            let is_image_tool = !act.viewed_images.is_empty();
                            let mcp_info = crate::tool_inspector::parse_mcp_display(act);
                            let is_mcp_tool = mcp_info.is_some();
                            let is_file_edit = crate::tool_inspector::is_file_edit_tool(act);
                            let is_shell_tool = tool_lower == "run_command"
                                || tool_lower == "command_status"
                                || tool_lower == "run_python"
                                || name_lower.contains("command");
                            let is_search_tool = !act.search_results.is_empty()
                                || tool_lower.contains("search")
                                || tool_lower.contains("find")
                                || tool_lower.contains("browse")
                                || name_lower.contains("search")
                                || act.id.eq_ignore_ascii_case("google");

                            let title_owned: String = if is_image_tool {
                                t(loc, "Viewed image").to_string()
                            } else if let Some(ref info) = mcp_info
                                && !info.headline.is_empty()
                            {
                                info.headline.clone()
                            } else if is_mcp_tool {
                                t(loc, "MCP tool").to_string()
                            } else if !act.name.is_empty() {
                                act.name.clone()
                            } else if !act.tool_name.is_empty() {
                                act.tool_name.clone()
                            } else {
                                t(loc, "Remote tool execution").to_string()
                            };

                            let detail_owned: String = if is_image_tool {
                                act.viewed_images
                                    .iter()
                                    .map(|p| {
                                        std::path::Path::new(p)
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or_else(|| p.clone())
                                    })
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            } else if !act.detail.is_empty() {
                                act.detail.clone()
                            } else if !act.explanation.is_empty() {
                                act.explanation.clone()
                            } else if !act.summary.is_empty() {
                                act.summary.clone()
                            } else if !act.command.is_empty() {
                                act.command.clone()
                            } else {
                                act.action.clone()
                            };

                            let tool_icon_warn = if !pal.is_dark {
                                Color::from_rgb(0.60, 0.30, 0.0)
                            } else {
                                warning
                            };
                            let tool_icon: Element<'_, Message> = if act.policy_blocked {
                                Icon::Flag.view(13.0, tool_icon_warn).into()
                            } else if act.failed {
                                Icon::Close.view(13.0, error_color).into()
                            } else if is_image_tool {
                                Icon::Image.view(13.5, accent).into()
                            } else if is_search_tool {
                                Icon::Search.view(13.5, text_secondary).into()
                            } else if is_shell_tool {
                                Icon::Terminal.view(13.5, text_secondary).into()
                            } else if is_mcp_tool {
                                Icon::Plug.view(13.5, accent).into()
                            } else {
                                Icon::Check.view(13.0, success).into()
                            };

                            let has_inspector = !act.command.is_empty()
                                || !act.output.is_empty()
                                || !act.detail.is_empty()
                                || !act.explanation.is_empty()
                                || !act.summary.is_empty()
                                || !act.action.is_empty()
                                || !act.viewed_images.is_empty()
                                || !act.search_results.is_empty()
                                || (is_mcp_tool && !act.tool_name.is_empty());
                            let msg_key = if !msg.response_id.is_empty() {
                                msg.response_id.as_str()
                            } else if !msg.request_id.is_empty() {
                                msg.request_id.as_str()
                            } else {
                                ""
                            };
                            let tool_card_key = if !msg_key.is_empty() {
                                if !act.id.is_empty() {
                                    format!("{msg_key}:id:{}", act.id)
                                } else {
                                    format!("{msg_key}:idx:{tool_idx}")
                                }
                            } else if !act.id.is_empty() {
                                format!("m{idx}:id:{}", act.id)
                            } else {
                                format!("m{idx}:idx:{tool_idx}")
                            };
                            let card_expanded =
                                has_inspector && self.expanded_tool_cards.contains(&tool_card_key);

                            let warn_fg = if !pal.is_dark {
                                Color::from_rgb(0.60, 0.30, 0.0)
                            } else {
                                warning
                            };
                            let mut act_row = row![
                                tool_icon,
                                text(title_owned)
                                    .size(12.5)
                                    .font(font_medium())
                                    .color(if act.policy_blocked {
                                        warn_fg
                                    } else if act.failed {
                                        error_color
                                    } else {
                                        text_primary
                                    }),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center)
                            .width(Fill);
                            if !detail_owned.is_empty() {
                                act_row = act_row.push(
                                    text(truncate_single_line(&detail_owned, 72))
                                        .size(12.0)
                                        .color(text_secondary),
                                );
                            }
                            act_row = act_row.push(space::horizontal());
                            if act.duration_ms > 0 {
                                act_row = act_row.push(
                                    text(format_tool_duration(act.duration_ms, loc))
                                        .size(11.0)
                                        .color(text_muted),
                                );
                            }
                            if has_inspector {
                                act_row = act_row.push(if card_expanded {
                                    Icon::ChevronDown.view(13.0, text_muted)
                                } else {
                                    Icon::ChevronRight.view(13.0, text_muted)
                                });
                            }

                            let act_content: Element<'_, Message> = if act.policy_blocked {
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
                                column![act_row, policy_pill].spacing(4).width(Fill).into()
                            } else {
                                act_row.into()
                            };

                            if has_inspector {
                                activity_col = activity_col.push(
                                    button(act_content)
                                        .on_press(Message::ToggleToolCard(tool_card_key))
                                        .padding([4, 6])
                                        .width(Fill)
                                        .style(move |_, status| {
                                            ghost_btn_style(status, bg_hover, text_primary, 7.0)
                                        }),
                                );
                            } else {
                                activity_col = activity_col.push(
                                    container(act_content).padding([3, 6]).width(Fill),
                                );
                            }

                            if card_expanded {
                                activity_col = activity_col.push(self.view_tool_card_expanded(
                                    act,
                                    mcp_info.as_ref(),
                                    is_shell_tool,
                                    is_mcp_tool,
                                    is_image_tool,
                                    is_search_tool,
                                    is_file_edit,
                                    idx,
                                    tool_idx,
                                    detail_owned,
                                ));
                            }
                        }
                        if has_policy_blocked {
                            activity_col = activity_col.push(
                                text(t(
                                    loc,
                                    "Try retrying without raw screenshot text, or specify the target file path and contents explicitly.",
                                ))
                                .size(11.5)
                                .color(text_secondary)
                                .wrapping(text::Wrapping::WordOrGlyph),
                            );
                        }
                        if show_status_text {
                            activity_col = activity_col.push(
                                text(msg.status_text.trim())
                                    .size(12.5)
                                    .color(text_secondary)
                                    .wrapping(text::Wrapping::WordOrGlyph),
                            );
                        }
                        let activity_card = container(activity_col)
                            .padding([10, 14])
                            .width(Fill)
                            .style(move |_| container::Style {
                                background: Some(Background::Color(bg_thought)),
                                border: Border {
                                    radius: 12.0.into(),
                                    width: 1.0,
                                    color: if has_policy_blocked {
                                        warn_border
                                    } else {
                                        border_subtle
                                    },
                                },
                                ..container::Style::default()
                            });
                        content = content.push(activity_card);
        content
    }
}
