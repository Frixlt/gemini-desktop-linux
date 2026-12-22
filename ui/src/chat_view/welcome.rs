#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    /// Welcome screen matching the original 1:1: centered title + compact white composer + [Chat | Task] toggle.
    pub(super) fn view_welcome(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let bg_segment = pal.bg_segment;
        let bg_composer = pal.bg_composer;
        let accent = pal.accent;

        let heading: Element<'_, Message> = if self.temporary_chat {
            column![
                row![
                    Icon::TempChat.view(24.0, accent),
                    text(t(loc, "Temporary chat"))
                        .size(26)
                        .font(font_semibold())
                        .color(text_strong),
                ]
                .spacing(9)
                .align_y(Alignment::Center),
                text(t(loc, "This chat won't appear in recent history or be saved."))
                    .size(13.5)
                    .color(text_secondary),
            ]
            .spacing(8)
            .align_x(Alignment::Center)
            .into()
        } else if let Some(bot_id) = &self.active_bot_id
            && let Some(bot) = self.find_bot(bot_id)
        {
            column![
                row![
                    Icon::Gem.view(22.0, accent),
                    text(&bot.name)
                        .size(26)
                        .font(font_semibold())
                        .color(text_strong),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text(&bot.description)
                    .size(13.5)
                    .color(text_secondary),
            ]
            .spacing(8)
            .align_x(Alignment::Center)
            .into()
        } else if self.composer_mode == ComposerMode::Task {
            text(t(loc, "What can I help you get done?"))
                .size(28)
                .font(font_regular())
                .color(text_strong)
                .into()
        } else {
            text(t(loc, "Where should we start?"))
                .size(30)
                .font(font_regular())
                .color(text_strong)
                .into()
        };

        // [ Chat | Task ] segmented toggle directly below the composer (core original app UI).
        let is_chat = self.composer_mode == ComposerMode::Chat;
        let seg_btn = |label: &'static str, active: bool, mode: ComposerMode| {
            button(
                text(label)
                    .size(13)
                    .font(if active { font_medium() } else { font_regular() })
                    .color(if active { text_strong } else { text_secondary }),
            )
            .on_press(Message::SetComposerMode(mode))
            .padding([6, 16])
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: if active {
                        Some(Background::Color(bg_composer))
                    } else if hovered {
                        Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.28)))
                    } else {
                        None
                    },
                    text_color: if active { text_strong } else { text_secondary },
                    border: Border {
                        radius: 16.0.into(),
                        ..Border::default()
                    },
                    shadow: if active {
                        Shadow {
                            color: Color::from_rgba(0.0, 0.0, 0.0, 0.08),
                            offset: Vector::new(0.0, 1.0),
                            blur_radius: 4.0,
                        }
                    } else {
                        Shadow::default()
                    },
                    ..button::Style::default()
                }
            })
        };

        let mode_toggle = container(
            row![
                seg_btn(t(loc, "Chat"), is_chat, ComposerMode::Chat),
                seg_btn(t(loc, "Tasks"), !is_chat, ComposerMode::Task),
            ]
            .spacing(2)
            .align_y(Alignment::Center),
        )
        .padding(3)
        .style(move |_| container::Style {
            background: Some(Background::Color(if pal.is_dark {
                bg_segment
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, 0.03)
            })),
            border: Border {
                radius: 20.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });

        let mut welcome_composer_col = column![]
            .spacing(10)
            .align_x(Alignment::Center)
            .width(Fill);
        if let Some(queued_panel) = self.view_queued_panel() {
            welcome_composer_col = welcome_composer_col.push(queued_panel);
        }
        welcome_composer_col = welcome_composer_col
            .push(self.view_composer(true))
            .push(mode_toggle);

        container(
            column![
                space::vertical().height(Length::FillPortion(4)),
                column![heading, welcome_composer_col]
                    .spacing(24)
                    .align_x(Alignment::Center)
                    .max_width(WELCOME_MAX_WIDTH)
                    .width(Fill),
                space::vertical().height(Length::FillPortion(5)),
            ]
            .padding([0, 28])
            .align_x(Alignment::Center)
            .width(Fill)
            .height(Fill),
        )
        .center_x(Fill)
        .width(Fill)
        .height(Fill)
        .into()
    }

    pub(super) fn view_chat_messages(&self) -> Element<'_, Message> {
        let pal = &self.palette;
        let text_muted = pal.text_muted;
        let border_subtle = pal.border_subtle;
        let mut items: Vec<Element<'_, Message>> = Vec::with_capacity(self.messages.len() + 4);
        let mut last_header_ts: i64 = 0;

        for (idx, msg) in self.messages.iter().enumerate() {
            let ts = msg.timestamp_unix;
            if ts > 0 {
                let show_header = last_header_ts == 0
                    || (ts != last_header_ts
                        && (msg.is_scheduled_run
                            || (ts - last_header_ts).abs() >= 3600
                            || local_day_number(ts, self.local_tz_offset_secs)
                                != local_day_number(last_header_ts, self.local_tz_offset_secs)));
                if show_header {
                    let label = format_turn_timestamp(ts, self.local_tz_offset_secs, self.locale);
                    let line_left = container(space::horizontal())
                        .width(Fill)
                        .height(Length::Fixed(1.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(border_subtle)),
                            ..container::Style::default()
                        });
                    let line_right = container(space::horizontal())
                        .width(Fill)
                        .height(Length::Fixed(1.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(border_subtle)),
                            ..container::Style::default()
                        });
                    items.push(
                        row![
                            line_left,
                            text(label).size(11.5).color(text_muted),
                            line_right,
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center)
                        .width(Fill)
                        .into(),
                    );
                    last_header_ts = ts;
                }
            }
            let is_last = idx + 1 == self.messages.len();
            items.push(self.view_message(idx, msg, is_last));
        }

        let bg_or_remote_active = !self.is_streaming
            && (self.has_bg_stream_for_active_conv()
                || self
                    .active_conv_id
                    .as_deref()
                    .is_some_and(|cid| self.remote_in_progress_convs.contains(cid)));
        let last_is_user = self
            .messages
            .last()
            .is_some_and(|m| m.role == Role::User);
        if bg_or_remote_active && last_is_user {
            let loc = self.locale;
            let status_label: &str = if !self.remote_status.current_tool.is_empty() {
                self.remote_status.current_tool.as_str()
            } else {
                t(loc, "Thinking...")
            };
            items.push(
                container(crate::loading::inline(
                    pal,
                    self.loading_phase,
                    status_label,
                    14.0,
                    pal.text_secondary,
                ))
                .padding(Padding {
                    top: 4.0,
                    right: 0.0,
                    bottom: 4.0,
                    left: 6.0,
                })
                .width(Fill)
                .into(),
            );
        }

        if let Some(goals_card) = self.view_goals_card() {
            items.push(goals_card);
        }
        if let Some(edits_card) = self.view_inline_file_edits_and_review() {
            items.push(edits_card);
        }
        if let Some(bg_tasks_bar) = self.view_inline_bg_tasks_bar() {
            items.push(bg_tasks_bar);
        }

        items.push(space::vertical().height(Length::Fixed(16.0)).into());

        let scroll_fg = self.palette.text_primary;
        let bg_popover = pal.bg_popover;
        let bg_hover = pal.bg_hover;
        let is_dark = pal.is_dark;
        let chat_scroll = scrollable(
            container(
                column(items)
                    .spacing(22)
                    .padding(Padding {
                        top: 10.0,
                        right: 28.0,
                        bottom: 12.0,
                        left: 24.0,
                    })
                    .max_width(CONTENT_MAX_WIDTH)
                    .width(Fill),
            )
            .center_x(Fill)
            .width(Fill),
        )
        .id(CHAT_SCROLL_ID)
        .on_scroll(|vp| {
            let (content_h, view_h) = (vp.content_bounds().height, vp.bounds().height);
            let abs_y = vp.absolute_offset().y;
            Message::ChatScrolled(ChatViewport {
                rel_y: vp.relative_offset().y,
                abs_y,
                gap: (content_h - view_h - abs_y).max(0.0),
                overflow: content_h > view_h + 80.0,
            })
        })
        .height(Fill)
        .width(Fill)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::default().width(5).scroller_width(5),
        ))
        .style(move |_, status| AppTheme::subtle_scrollable_style_with_fg(scroll_fg, status));

        // Always keep chat_scroll's tree position (Stack child 0) fixed so toggling chat_scrolled_up
        // or the floating Ask Gemini pill doesn't cause iced to reset the Scrollable's internal offset.
        let mut chat_stack = stack![crate::selectable_text::selection_anchor_scope(chat_scroll)]
            .width(Fill)
            .height(Fill);
        if self.chat_scrolled_up {
            let shadow_alpha = if is_dark { 0.45 } else { 0.16 };
            let down_btn = button(
                container(Icon::ArrowDown.view(17.0, scroll_fg)).center(Fill),
            )
            .on_press(Message::ScrollChatToBottom)
            .padding(0)
            .width(Length::Fixed(36.0))
            .height(Length::Fixed(36.0))
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if hovered {
                        bg_hover
                    } else {
                        bg_popover
                    })),
                    text_color: scroll_fg,
                    border: Border {
                        radius: 18.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    shadow: Shadow {
                        color: Color::from_rgba(0.0, 0.0, 0.0, shadow_alpha),
                        offset: Vector::new(0.0, 3.0),
                        blur_radius: 12.0,
                    },
                    ..button::Style::default()
                }
            });
            let floating_down = container(down_btn)
                .width(Fill)
                .height(Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::End)
                .padding(Padding {
                    top: 0.0,
                    right: 0.0,
                    bottom: 10.0,
                    left: 0.0,
                });
            chat_stack = chat_stack.push(floating_down);
        }

        // Floating "↳ Ask Gemini" pill positioned in chat_scroll viewport-local coordinates
        // directly below the mouse release point / selected text (flipping above if near bottom).
        let live_selection_ask = self
            .text_selection_ask
            .clone()
            .or_else(crate::selectable_text::current_selection_snapshot);
        if !self.has_any_overlay_open()
            && self.active_section == ActiveSection::Chat
            && let Some(sel) = live_selection_ask
            && let Some(vp_size) = sel.viewport_size
        {
            let text_strong = pal.text_strong;
            let pill_w = 156.0_f32;
            let pill_h = 34.0_f32;
            let x = (sel.anchor.x - pill_w * 0.5)
                .clamp(12.0, (vp_size.width - pill_w - 12.0).max(12.0));
            let y = if sel.anchor.y + 12.0 + pill_h <= vp_size.height - 12.0 {
                (sel.anchor.y + 12.0).max(8.0)
            } else {
                (sel.anchor.y - pill_h - 12.0).max(8.0)
            };
            let ask_pill = button(
                row![
                    text("↳").size(13.5).color(text_strong),
                    text(t(self.locale, "Ask Gemini"))
                        .size(12.5)
                        .font(font_medium())
                        .color(text_strong),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(Message::AskGeminiWithSelection)
            .padding([7, 13])
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if hovered {
                        bg_hover
                    } else {
                        bg_popover
                    })),
                    text_color: text_strong,
                    border: Border {
                        radius: 17.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    shadow: Shadow {
                        color: Color::from_rgba(0.0, 0.0, 0.0, 0.36),
                        offset: Vector::new(0.0, 4.0),
                        blur_radius: 14.0,
                    },
                    ..button::Style::default()
                }
            });
            let floating_ask = container(ask_pill)
                .width(Fill)
                .height(Fill)
                .align_x(iced::alignment::Horizontal::Left)
                .align_y(iced::alignment::Vertical::Top)
                .padding(Padding {
                    top: y,
                    right: 0.0,
                    bottom: 0.0,
                    left: x,
                });
            chat_stack = chat_stack.push(floating_ask);
        }
        let chat_area: Element<'_, Message> = chat_stack.into();

        column![chat_area, self.view_chat_composer_dock()]
            .width(Fill)
            .height(Fill)
            .into()
    }

}
