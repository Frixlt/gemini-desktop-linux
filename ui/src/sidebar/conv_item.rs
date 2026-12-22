#![allow(unused_imports)]
use super::*;

impl App {
    pub(super) fn view_conv_item<'a>(&'a self, c: &'a ConversationSummary) -> Element<'a, Message> {
        self.view_conv_item_inner(c, None, 0, false, false)
    }

    pub(super) fn view_conv_item_inner<'a>(
        &'a self,
        c: &'a ConversationSummary,
        folder_child_count: Option<usize>,
        active_subagents: usize,
        child_needs_approval: bool,
        indented: bool,
    ) -> Element<'a, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let is_active = self.active_section == ActiveSection::Chat
            && self.active_conv_id.as_deref() == Some(c.conversation_id.as_str());
        let is_renaming = self.renaming_conv_id.as_deref() == Some(c.conversation_id.as_str());
        let is_in_progress = self.is_conv_summary_in_progress(c) || active_subagents > 0;
        let needs_approval = self.is_conv_needing_approval(c) || child_needs_approval;

        let bg_hover = pal.bg_hover;
        let bg_active = pal.bg_active;
        let bg_nav_active = pal.bg_nav_active;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let success = pal.success;
        let warning = pal.warning;

        if is_renaming {
            return self.view_conv_item_rename();
        }

        let is_hovered =
            self.hovered_conv_id.as_deref() == Some(c.conversation_id.as_str());
        let is_menu_target =
            self.conv_menu_target.as_deref() == Some(c.conversation_id.as_str());
        let show_more = is_active || is_hovered || is_menu_target;
        let cleaned_title = strip_workspace_context_prefix(&c.title);
        let fallback_title = if c.is_subagent_conversation() {
            format!("{} · {}", t(loc, "Subagents"), &c.conversation_id[..c.conversation_id.len().min(8)])
        } else {
            c.conversation_id.clone()
        };
        let raw_title = if cleaned_title.is_empty() {
            fallback_title.as_str()
        } else {
            cleaned_title
        };
        let show_unread_dot = c.has_unread && !indented && !c.is_subagent_conversation();
        let has_right_badge =
            is_in_progress || needs_approval || c.pinned || show_unread_dot || indented;
        let base_units = if show_more && needs_approval && active_subagents > 0 {
            19
        } else if show_more && (c.pinned || is_in_progress || needs_approval) {
            21
        } else if show_more {
            24
        } else if needs_approval && active_subagents > 0 {
            18
        } else if is_in_progress {
            20
        } else if has_right_badge {
            27
        } else {
            30
        };
        let display_title =
            truncate_single_line(raw_title, sidebar_text_units(self.sidebar_width, base_units));

        // 3-step pulse alpha updated by a low-frequency 700ms timer only while conversations are in progress.
        let pulse_alpha = match self.in_progress_pulse_phase {
            0 => 1.0_f32,
            1 | 3 => 0.58_f32,
            _ => 0.26_f32,
        };
        let make_pulse_dot = |dot_color: Color, alpha: f32, active_count: usize| -> Element<'_, Message> {
            if active_count > 0 {
                let bg = Color::from_rgba(dot_color.r, dot_color.g, dot_color.b, (alpha * 0.85).max(0.55));
                let halo_border = Color::from_rgba(dot_color.r, dot_color.g, dot_color.b, alpha * 0.35);
                let num_color = if pal.is_dark {
                    Color::from_rgb(0.04, 0.12, 0.06)
                } else {
                    Color::WHITE
                };
                let label = active_count.to_string();
                let mut badge = container(
                    text(label)
                        .size(9.5)
                        .font(font_medium())
                        .color(num_color)
                        .wrapping(text::Wrapping::None),
                )
                .height(Length::Fixed(16.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg)),
                    border: Border {
                        radius: 8.0.into(),
                        width: 1.5,
                        color: halo_border,
                    },
                    ..container::Style::default()
                });
                if active_count < 10 {
                    badge = badge.width(Length::Fixed(16.0));
                } else {
                    badge = badge.padding([0, 4]);
                }
                badge.into()
            } else {
                let core = Color::from_rgba(dot_color.r, dot_color.g, dot_color.b, alpha);
                let halo = Color::from_rgba(dot_color.r, dot_color.g, dot_color.b, alpha * 0.28);
                container(
                    container(space::horizontal())
                        .width(Length::Fixed(6.0))
                        .height(Length::Fixed(6.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(core)),
                            border: Border {
                                radius: 3.0.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        }),
                )
                .width(Length::Fixed(12.0))
                .height(Length::Fixed(12.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_| container::Style {
                    background: Some(Background::Color(halo)),
                    border: Border {
                        radius: 6.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                })
                .into()
            }
        };

        // Match the original app: unread rows use regular font weight + a blue dot,
        // while only the selected row uses medium weight + emphasized text.
        // Distinguish subagent/agent threads from regular chats with a subtle sparkle icon.
        let mut title_row = row![].spacing(6).align_y(Alignment::Center).width(Fill);
        if c.is_agent_conversation() {
            title_row = title_row.push(Icon::Sparkle.view(
                12.0,
                if is_active { accent } else { text_muted },
            ));
        }
        title_row = title_row
            .push(
                text(display_title)
                    .size(13)
                    .font(if is_active {
                        font_medium()
                    } else {
                        font_regular()
                    })
                    .color(if is_active {
                        text_strong
                    } else {
                        text_primary
                    })
                    .wrapping(text::Wrapping::None),
            )
            .push(space::horizontal());
        let title_btn = button(title_row)
            .on_press(Message::SelectConversation(
                c.conversation_id.clone(),
                c.title.clone(),
            ))
            .width(Fill)
            .padding(Padding {
                top: 6.0,
                right: if show_more || has_right_badge { 4.0 } else { 10.0 },
                bottom: 6.0,
                left: if folder_child_count.is_some() { 2.0 } else { 10.0 },
            })
            .style(move |_, _| button::Style {
                background: None,
                text_color: if is_active { text_strong } else { text_primary },
                ..button::Style::default()
            });
        let tooltip_title: String = {
            let mut chars = raw_title.chars();
            let head: String = chars.by_ref().take(50).collect();
            if chars.next().is_some() {
                format!("{head}…")
            } else {
                head
            }
        };
        let tip_bg = self.palette.bg_popover;
        let tip_border = self.palette.border_subtle;
        let tip_text = self.palette.text_primary;
        let title_btn = tooltip(
            title_btn,
            container(text(tooltip_title).size(12.0).color(tip_text))
                .padding([5, 9])
                .style(move |_| container::Style {
                    background: Some(Background::Color(tip_bg)),
                    border: Border {
                        radius: 8.0.into(),
                        width: 1.0,
                        color: tip_border,
                    },
                    ..container::Style::default()
                }),
            tooltip::Position::Right,
        )
        .gap(6.0);

        let mut row_items = row![].spacing(2).align_y(Alignment::Center).width(Fill);
        if let Some(kid_cnt) = folder_child_count {
            let expanded = self
                .expanded_subagent_folders
                .contains(&c.conversation_id);
            let folder_ic = if expanded {
                Icon::FolderOpen.view(14.0, accent)
            } else {
                Icon::Folder.view(14.0, text_secondary)
            };
            let folder_hover_bg = if is_active { bg_active } else { bg_nav_active };
            let folder_btn = button(
                row![
                    folder_ic,
                    text(kid_cnt.to_string())
                        .size(10.0)
                        .font(font_medium())
                        .color(if expanded { accent } else { text_muted }),
                ]
                .spacing(3)
                .align_y(Alignment::Center),
            )
            .on_press(Message::ToggleSubagentFolder(c.conversation_id.clone()))
            .padding([4, 6])
            .style(move |_, status| ghost_btn_style(status, folder_hover_bg, text_primary, 10.0));
            row_items = row_items.push(
                container(folder_btn).padding(Padding {
                    top: 0.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 4.0,
                }),
            );
        }
        row_items = row_items.push(title_btn);
        if self.chat_notify.is_enabled(&c.conversation_id) {
            row_items = row_items.push(Icon::BellRing.view(12.0, accent));
        }

        let make_approval_flag = || -> Element<'_, Message> {
            let bg = Color::from_rgba(warning.r, warning.g, warning.b, 0.16);
            let border_col = Color::from_rgba(warning.r, warning.g, warning.b, 0.45);
            container(Icon::Flag.view(11.5, warning))
                .width(Length::Fixed(18.0))
                .height(Length::Fixed(18.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg)),
                    border: Border {
                        radius: 9.0.into(),
                        width: 1.0,
                        color: border_col,
                    },
                    ..container::Style::default()
                })
                .into()
        };

        if show_more {
            if needs_approval && active_subagents > 0 {
                row_items = row_items
                    .push(make_approval_flag())
                    .push(make_pulse_dot(success, pulse_alpha, active_subagents));
            } else if needs_approval {
                row_items = row_items.push(make_approval_flag());
            } else if is_in_progress {
                row_items = row_items.push(make_pulse_dot(success, pulse_alpha, active_subagents));
            } else if c.pinned {
                row_items = row_items.push(Icon::Pin.view(12.5, text_secondary));
            }
            let more_hover_bg = if is_active { bg_active } else { bg_nav_active };
            let more_btn = button(
                container(Icon::MoreVert.view(15.0, text_primary)).center(Fill),
            )
            .on_press(Message::OpenConvMenu(c.conversation_id.clone()))
            .padding(0)
            .width(Length::Fixed(24.0))
            .height(Length::Fixed(24.0))
            .style(move |_, status| ghost_btn_style(status, more_hover_bg, text_primary, 12.0));
            row_items = row_items.push(
                container(more_btn).padding(Padding {
                    top: 0.0,
                    right: 4.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
            );
        } else if needs_approval && active_subagents > 0 {
            let compact_badge = self.sidebar_width < 260.0;
            let right_el: Element<'_, Message> = if compact_badge {
                row![
                    make_approval_flag(),
                    make_pulse_dot(success, pulse_alpha, active_subagents),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .into()
            } else {
                let badge_bg = Color::from_rgba(success.r, success.g, success.b, 0.12);
                let badge_border = Color::from_rgba(success.r, success.g, success.b, 0.32);
                let badge = container(
                    row![
                        make_pulse_dot(success, pulse_alpha, active_subagents),
                        text(t(loc, "In progress"))
                            .size(10.5)
                            .font(font_medium())
                            .color(success),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([2, 6])
                .style(move |_| container::Style {
                    background: Some(Background::Color(badge_bg)),
                    border: Border {
                        radius: 9.0.into(),
                        width: 1.0,
                        color: badge_border,
                    },
                    ..container::Style::default()
                });
                row![make_approval_flag(), badge]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .into()
            };
            row_items = row_items.push(container(right_el).padding(Padding {
                top: 0.0,
                right: 6.0,
                bottom: 0.0,
                left: 0.0,
            }));
        } else if needs_approval {
            row_items = row_items.push(
                container(make_approval_flag()).padding(Padding {
                    top: 0.0,
                    right: 8.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
            );
        } else if is_in_progress {
            let compact_badge = self.sidebar_width < 260.0;
            if compact_badge {
                row_items = row_items.push(
                    container(make_pulse_dot(success, pulse_alpha, active_subagents)).padding(
                        Padding {
                            top: 0.0,
                            right: 8.0,
                            bottom: 0.0,
                            left: 0.0,
                        },
                    ),
                );
            } else {
                let badge_bg = Color::from_rgba(success.r, success.g, success.b, 0.12);
                let badge_border = Color::from_rgba(success.r, success.g, success.b, 0.32);
                let badge = container(
                    row![
                        make_pulse_dot(success, pulse_alpha, active_subagents),
                        text(t(loc, "In progress"))
                            .size(10.5)
                            .font(font_medium())
                            .color(success),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([2, 6])
                .style(move |_| container::Style {
                    background: Some(Background::Color(badge_bg)),
                border: Border {
                    radius: 9.0.into(),
                    width: 1.0,
                    color: badge_border,
                },
                ..container::Style::default()
            });
                row_items = row_items.push(
                    container(badge).padding(Padding {
                        top: 0.0,
                        right: 6.0,
                        bottom: 0.0,
                        left: 0.0,
                    }),
                );
            }
        } else if c.pinned {
            row_items = row_items.push(
                container(Icon::Pin.view(13.0, text_secondary)).padding(Padding {
                    top: 0.0,
                    right: 10.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
            );
        } else if show_unread_dot {
            let unread_dot = container(space::horizontal())
                .width(Length::Fixed(6.5))
                .height(Length::Fixed(6.5))
                .style(move |_| container::Style {
                    background: Some(Background::Color(accent)),
                    border: Border {
                        radius: 3.25.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                });
            row_items = row_items.push(
                container(unread_dot).padding(Padding {
                    top: 0.0,
                    right: 10.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
            );
        } else if indented || c.is_subagent_conversation() {
            let done_icon = Icon::Check.view(12.0, Color { a: 0.55, ..text_muted });
            row_items = row_items.push(
                container(done_icon).padding(Padding {
                    top: 0.0,
                    right: 8.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
            );
        }

        // Wrap the whole row in a unified rounded pill so the `⋮` button sits naturally inside the right edge.
        let pill = container(row_items)
            .width(Fill)
            .style(move |_| container::Style {
                background: if is_active {
                    Some(Background::Color(bg_nav_active))
                } else if is_hovered || is_menu_target {
                    Some(Background::Color(bg_hover))
                } else {
                    None
                },
                border: Border {
                    radius: 16.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            });

        let item: Element<'_, Message> = mouse_area(pill)
            .on_enter(Message::HoverConv(c.conversation_id.clone()))
            .on_exit(Message::LeaveConv(c.conversation_id.clone()))
            .into();

        if indented {
            container(item)
                .padding(Padding {
                    top: 0.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 18.0,
                })
                .width(Fill)
                .into()
        } else {
            item
        }
    }
}
