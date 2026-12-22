#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_main_top_bar(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let danger = pal.danger;

        // Ultra-minimal main top bar matching the original app:
        // When the sidebar is open, show only the temporary chat icon button at top-right.
        let mut header_row = row![].spacing(8).align_y(Alignment::Center);

        if !self.sidebar_open {
            header_row = header_row
                .push(
                    button(container(Icon::SidebarToggle.view(17.0, text_secondary)).center(Fill))
                        .on_press(Message::ToggleSidebar)
                        .width(Length::Fixed(32.0))
                        .height(Length::Fixed(32.0))
                        .style(move |_, status| {
                            ghost_btn_style(status, bg_hover, text_secondary, 16.0)
                        }),
                )
                .push(sparkle_color(18.0))
                .push(
                    text("Gemini")
                        .size(17)
                        .font(font_semibold())
                        .color(text_strong),
                );
        }

        if self.active_section == ActiveSection::Chat && self.active_conv_is_monothread {
            header_row = header_row.push(
                container(
                    row![
                        Icon::Sparkle.view(14.0, accent),
                        text(t(loc, "Agent"))
                            .size(12.5)
                            .font(font_medium())
                            .color(accent),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .padding([4, 10])
                .style(move |_| container::Style {
                    background: Some(Background::Color(accent_soft)),
                    border: Border {
                        radius: 14.0.into(),
                        width: 1.0,
                        color: accent,
                    },
                    ..container::Style::default()
                }),
            );
            if !self.agent_runs.is_empty() {
                let runs_label = format!("{} ({})", t(loc, "Agent tasks"), self.agent_runs.len());
                let runs_open = self.agent_runs_open;
                header_row = header_row.push(
                    button(
                        text(runs_label)
                            .size(12.0)
                            .font(font_medium())
                            .color(if runs_open { accent } else { text_secondary }),
                    )
                    .on_press(Message::ToggleAgentRunsPanel)
                    .padding([4, 10])
                    .style(move |_, status| {
                        let hovered = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if runs_open {
                                accent_soft
                            } else if hovered {
                                bg_hover
                            } else {
                                bg_composer
                            })),
                            text_color: if runs_open { accent } else { text_secondary },
                            border: Border {
                                radius: 14.0.into(),
                                width: 1.0,
                                color: if runs_open { accent } else { border_subtle },
                            },
                            ..button::Style::default()
                        }
                    }),
                );
            }
        }

        // In existing conversations, place the refresh icon + `⋮` options menu at top-right;
        // on home/sections, show the temporary chat icon.
        let in_active_conv = self.active_section == ActiveSection::Chat
            && self.active_conv_id.is_some()
            && (!self.messages.is_empty() || self.loading_history);

        let right_top_btn: Element<'_, Message> = if in_active_conv {
            let can_refresh =
                !self.is_streaming && !self.refreshing_conversation && !self.loading_history;
            let refresh_fg = if can_refresh {
                text_secondary
            } else {
                text_muted
            };
            let refresh_tip = if self.manual_refresh_in_flight {
                t(loc, "Refreshing...")
            } else {
                t(loc, "Refresh conversation (Ctrl+R)")
            };
            let refresh_inner: Element<'_, Message> = if self.manual_refresh_in_flight {
                crate::loading::spinner(pal, self.loading_phase, 4.0)
            } else {
                Icon::Refresh.view(17.5, refresh_fg).into()
            };
            let refresh_btn = tooltip(
                button(container(refresh_inner).center(Fill))
                    .on_press_maybe(can_refresh.then_some(Message::RefreshActiveConversation))
                    .width(Length::Fixed(36.0))
                    .height(Length::Fixed(36.0))
                    .style(move |_, status| ghost_btn_style(status, bg_hover, refresh_fg, 18.0)),
                container(text(refresh_tip).size(11.5).color(text_primary))
                    .padding([5, 9])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
                tooltip::Position::Bottom,
            );

            let menu_open = self.header_conv_menu_open;
            let more_btn = button(container(Icon::MoreVert.view(19.0, text_primary)).center(Fill))
                .on_press(Message::ToggleHeaderConvMenu)
                .width(Length::Fixed(36.0))
                .height(Length::Fixed(36.0))
                .style(move |_, status| {
                    if menu_open {
                        button::Style {
                            background: Some(Background::Color(bg_hover)),
                            text_color: text_primary,
                            border: Border {
                                radius: 18.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }
                    } else {
                        ghost_btn_style(status, bg_hover, text_primary, 18.0)
                    }
                });

            let mut right_row = row![].spacing(4).align_y(Alignment::Center);
            let is_active_agent_conv = self
                .active_conv_id
                .as_deref()
                .and_then(|cid| self.conversations.iter().find(|c| c.conversation_id == cid))
                .is_some_and(|c| c.is_agent_conversation());
            if is_active_agent_conv && self.selected_target_device().is_some() {
                let can_bind = !self.is_streaming && !self.loading_history;
                right_row = right_row.push(
                    button(
                        row![
                            Icon::Laptop.view(14.0, accent),
                            text(t(loc, "Connect PC"))
                                .size(12.0)
                                .font(font_medium())
                                .color(accent),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    )
                    .on_press_maybe(can_bind.then_some(Message::BindSubagentToLocalPC))
                    .padding([5, 10])
                    .style(move |_, status| ghost_btn_style(status, accent_soft, accent, 14.0)),
                );
            }
            let (live_dot_color, live_label, live_tip) = if self.is_streaming
                || (self.daemon_connected
                    && self.live_stream_connected
                    && self.remote_status.punctual_connected)
            {
                (
                    self.palette.success,
                    t(loc, "Live"),
                    t(loc, "Direct stream active — updates arrive automatically (click to sync now)"),
                )
            } else if self.daemon_connected && self.live_stream_connected {
                (
                    accent,
                    t(loc, "Syncing"),
                    t(loc, "Daemon connected, waiting for direct remote stream (click to refresh)"),
                )
            } else {
                (
                    danger,
                    t(loc, "Stream off"),
                    t(loc, "Direct stream disconnected — reconnecting automatically (click to refresh)"),
                )
            };
            let live_pill = tooltip(
                button(
                    row![
                        container(space::horizontal())
                            .width(Length::Fixed(7.0))
                            .height(Length::Fixed(7.0))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(live_dot_color)),
                                border: Border {
                                    radius: 4.0.into(),
                                    ..Border::default()
                                },
                                ..container::Style::default()
                            }),
                        text(live_label)
                            .size(11.5)
                            .font(font_medium())
                            .color(text_secondary),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .on_press_maybe(can_refresh.then_some(Message::RefreshActiveConversation))
                .padding([5, 9])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_secondary, 14.0)),
                container(text(live_tip).size(11.5).color(text_primary))
                    .padding([5, 9])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
                tooltip::Position::Bottom,
            );

            let active_cid = self.active_conv_id.clone().unwrap_or_default();
            let notify_on = self.chat_notify.is_enabled(&active_cid);
            let bell_fg = if notify_on { accent } else { text_secondary };
            let bell_tip = if notify_on {
                t(loc, "Disable notifications")
            } else {
                t(loc, "Notify on finish / approval")
            };
            let bell_btn = tooltip(
                button(
                    container(
                        if notify_on {
                            Icon::BellRing.view(17.5, bell_fg)
                        } else {
                            Icon::Bell.view(17.5, bell_fg)
                        },
                    )
                    .center(Fill),
                )
                .on_press(Message::ToggleChatNotify(active_cid))
                .width(Length::Fixed(34.0))
                .height(Length::Fixed(34.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, bell_fg, 17.0)),
                container(text(bell_tip).size(11.5).color(text_primary))
                    .padding([5, 9])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
                tooltip::Position::Bottom,
            );

            let goals_open = self.goals.editor_open;
            let goals_fg = if goals_open { accent } else { text_secondary };
            let goals_btn = tooltip(
                button(container(Icon::Progress.view(17.0, goals_fg)).center(Fill))
                    .on_press(Message::ToggleGoalsEditor)
                    .width(Length::Fixed(34.0))
                    .height(Length::Fixed(34.0))
                    .style(move |_, status| ghost_btn_style(status, bg_hover, goals_fg, 17.0)),
                container(text(t(loc, "Goals & Tasks")).size(11.5).color(text_primary))
                    .padding([5, 9])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
                tooltip::Position::Bottom,
            );

            right_row
                .push(live_pill)
                .push(goals_btn)
                .push(refresh_btn)
                .push(bell_btn)
                .push(more_btn)
                .into()
        } else {
            let temp_active = self.temporary_chat;
            let temp_fg = if temp_active { accent } else { text_secondary };
            if temp_active {
                button(
                    row![
                        Icon::TempChat.view(16.0, temp_fg),
                        text(t(loc, "Temporary chat"))
                            .size(12)
                            .font(font_medium())
                            .color(temp_fg),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::ToggleTemporary)
                .padding([5, 11])
                .style(move |_, _| button::Style {
                    background: Some(Background::Color(accent_soft)),
                    text_color: temp_fg,
                    border: Border {
                        radius: 16.0.into(),
                        width: 1.0,
                        color: accent,
                    },
                    ..button::Style::default()
                })
                .into()
            } else {
                button(container(Icon::TempChat.view(19.0, text_primary)).center(Fill))
                    .on_press(Message::ToggleTemporary)
                    .width(Length::Fixed(36.0))
                    .height(Length::Fixed(36.0))
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 18.0))
                    .into()
            }
        };

        let swarm_open = self.swarm.open;
        let swarm_active = self
            .swarm
            .snapshot
            .as_ref()
            .map(|s| s.total_active)
            .unwrap_or(self.swarm.list.total_active_slots);
        let swarm_cap = self
            .swarm
            .snapshot
            .as_ref()
            .map(|s| s.total_capacity)
            .unwrap_or(self.swarm.list.total_capacity_slots)
            .max(15);
        let swarm_label = if swarm_active > 0 {
            format!("Swarm {swarm_active}/{swarm_cap}")
        } else {
            "Swarm".to_string()
        };
        let swarm_fg = if swarm_open || swarm_active > 0 {
            accent
        } else {
            text_secondary
        };
        let swarm_btn = button(
            row![
                Icon::Sparkle.view(13.5, swarm_fg),
                text(swarm_label)
                    .size(11.5)
                    .font(font_medium())
                    .color(swarm_fg),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .on_press(Message::ToggleSwarmPanel)
        .padding([5, 10])
        .style(move |_, status| {
            if swarm_open {
                button::Style {
                    background: Some(Background::Color(accent_soft)),
                    text_color: accent,
                    border: Border {
                        radius: 14.0.into(),
                        width: 1.0,
                        color: accent,
                    },
                    ..button::Style::default()
                }
            } else {
                ghost_btn_style(status, bg_hover, swarm_fg, 14.0)
            }
        });

        header_row = header_row
            .push(space::horizontal())
            .push(swarm_btn)
            .push(right_top_btn);
        let top_bar = container(header_row).padding([10, 18]).width(Fill);
        top_bar.into()
    }
}
