#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_settings_remote_card(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let accent_fg = pal.accent_fg;
        let success = pal.success;
        let danger = pal.danger;

        // This PC remote control card
        let rs = &self.remote_status;
        let local_name = if !rs.device_name.is_empty() {
            rs.device_name.as_str()
        } else {
            self.daemon_label.as_str()
        };
        let (badge_dot, badge_text) = if !rs.current_tool.is_empty() {
            (
                accent,
                match loc {
                    Locale::Ko => crate::i18n::ko_fmt1("running", &rs.current_tool),
                    Locale::En => format!("Running: {}", rs.current_tool),
                    Locale::Ja => format!("実行中: {}", rs.current_tool),
                    Locale::Zh => format!("运行中: {}", rs.current_tool),
                    Locale::Ru => format!("Выполняется: {}", rs.current_tool),
                },
            )
        } else if rs.remote_enabled && rs.punctual_connected {
            (success, t(loc, "Remote connected").to_string())
        } else if rs.remote_enabled {
            (text_muted, t(loc, "Remote idle").to_string())
        } else {
            (text_muted, t(loc, "Remote off").to_string())
        };

        let status_badge = container(
            row![
                container(space::horizontal())
                    .width(Length::Fixed(7.0))
                    .height(Length::Fixed(7.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(badge_dot)),
                        border: Border {
                            radius: 4.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }),
                text(badge_text)
                    .size(11.5)
                    .font(font_medium())
                    .color(badge_dot),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .padding([3, 9])
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_composer)),
            border: Border {
                radius: 10.0.into(),
                width: 1.0,
                color: border_subtle,
            },
            ..container::Style::default()
        });

        let is_enabled = rs.remote_enabled;
        let toggle_fg = if is_enabled { text_primary } else { accent_fg };
        let toggle_content: Element<'_, Message> = if self.remote_busy {
            crate::loading::inline_button(
                pal,
                self.loading_phase,
                t(loc, "Working..."),
                12.5,
                toggle_fg,
            )
        } else {
            let toggle_label = if is_enabled {
                t(loc, "Disable remote control")
            } else {
                t(loc, "Enable remote control")
            };
            text(toggle_label)
                .size(12.5)
                .font(font_medium())
                .color(toggle_fg)
                .into()
        };
        let toggle_btn = button(toggle_content)
        .on_press_maybe((!self.remote_busy).then_some(Message::ToggleRemoteEnabled))
        .padding([6, 12])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if is_enabled {
                    if hovered { bg_hover } else { bg_composer }
                } else if hovered {
                    Color::from_rgba(accent.r, accent.g, accent.b, 0.88)
                } else {
                    accent
                })),
                text_color: if is_enabled { text_primary } else { accent_fg },
                border: Border {
                    radius: 10.0.into(),
                    width: if is_enabled { 1.0 } else { 0.0 },
                    color: border_subtle,
                },
                ..button::Style::default()
            }
        });

        let sync_btn = button(
            row![
                Icon::Refresh.view(13.0, text_primary),
                text(t(loc, "Re-register now")).size(12.5).color(text_primary),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .on_press_maybe((!self.remote_busy).then_some(Message::SyncRemoteRegistration))
        .padding([6, 12])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if hovered {
                    bg_hover
                } else {
                    bg_composer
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

        let remote_summary = match loc {
            Locale::Ko => crate::i18n::ko_fmt3(
                "daemon_stats",
                &rs.tool_count.to_string(),
                &rs.active_sessions.len().to_string(),
                if rs.punctual_connected {
                    "Connected"
                } else {
                    "Disconnected"
                }
            ),
            Locale::En => format!(
                "{} tools · {} active sessions · Punctual {}",
                rs.tool_count,
                rs.active_sessions.len(),
                if rs.punctual_connected {
                    "connected"
                } else {
                    "disconnected"
                }
            ),
            Locale::Ja => format!(
                "登録ツール {}件 · アクティブセッション {}件 · Punctual {}",
                rs.tool_count,
                rs.active_sessions.len(),
                if rs.punctual_connected {
                    "接続済み"
                } else {
                    "未接続"
                }
            ),
            Locale::Zh => format!(
                "已注册工具 {} 个 · 活跃会话 {} 个 · Punctual {}",
                rs.tool_count,
                rs.active_sessions.len(),
                if rs.punctual_connected {
                    "已连接"
                } else {
                    "未连接"
                }
            ),
            Locale::Ru => format!(
                "Инструментов: {} · активных сессий: {} · Punctual {}",
                rs.tool_count,
                rs.active_sessions.len(),
                if rs.punctual_connected {
                    "подключён"
                } else {
                    "отключён"
                }
            ),
        };

        let mut local_col = column![
            row![
                Icon::Laptop.view(16.0, text_strong),
                text(local_name)
                    .size(14.5)
                    .font(font_semibold())
                    .color(text_strong),
                space::horizontal(),
                status_badge,
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(remote_summary).size(12).color(text_secondary),
            row![toggle_btn, sync_btn]
                .spacing(8)
                .align_y(Alignment::Center),
        ]
        .spacing(8);

        // Allowed folders management
        let mut folders_col = column![
            row![
                text(t(loc, "Allowed folders"))
                    .size(12.5)
                    .font(font_semibold())
                    .color(text_strong),
                space::horizontal(),
                button(
                    row![
                        Icon::Plus.view(13.0, accent),
                        text(t(loc, "Choose folder"))
                            .size(12)
                            .font(font_medium())
                            .color(accent),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .on_press_maybe((!self.remote_busy).then_some(Message::PickRemoteFolder))
                .padding([4, 9])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if hovered {
                            bg_hover
                        } else {
                            accent_soft
                        })),
                        text_color: accent,
                        border: Border {
                            radius: 9.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(6);

        if rs.connected_folders.is_empty() {
            folders_col = folders_col.push(
                text(t(
                    loc,
                    "No allowed folders configured. (Tools run relative to default workspace)",
                ))
                    .size(11.5)
                    .color(text_muted),
            );
        } else {
            for folder in &rs.connected_folders {
                let folder_clone = folder.clone();
                folders_col = folders_col.push(
                    container(
                        row![
                            text(folder)
                                .size(12)
                                .color(text_primary)
                                .width(Fill)
                                .wrapping(text::Wrapping::WordOrGlyph),
                            button(container(Icon::Close.view(12.5, text_primary)).center(Fill))
                                .on_press_maybe(
                                    (!self.remote_busy)
                                        .then_some(Message::RemoveRemoteFolder(folder_clone)),
                                )
                                .padding(0)
                                .width(Length::Fixed(24.0))
                                .height(Length::Fixed(24.0))
                                .style(move |_, status| {
                                    let hovered = matches!(status, button::Status::Hovered);
                                    button::Style {
                                        background: Some(Background::Color(if hovered {
                                            Color::from_rgba(danger.r, danger.g, danger.b, 0.16)
                                        } else {
                                            bg_chip
                                        })),
                                        text_color: if hovered { danger } else { text_primary },
                                        border: Border {
                                            radius: 12.0.into(),
                                            width: 1.0,
                                            color: if hovered { danger } else { border_subtle },
                                        },
                                        ..button::Style::default()
                                    }
                                }),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding([6, 10])
                    .width(Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 9.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
                );
            }
        }

        let folder_input = text_input(
            t(loc, "Enter folder path (e.g. ~/dev)"),
            &self.folder_input_draft,
        )
            .on_input(Message::FolderDraftChanged)
            .on_submit(Message::AddRemoteFolderManual)
            .size(12.5)
            .padding([6, 10])
            .style(move |_, _| text_input::Style {
                background: Background::Color(bg_composer),
                border: Border {
                    radius: 9.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                icon: text_muted,
                placeholder: text_muted,
                value: text_primary,
                selection: accent_soft,
            });
        let add_folder_btn = button(
            text(t(loc, "Add"))
                .size(12)
                .font(font_medium())
                .color(text_primary),
        )
            .on_press_maybe(
                (!self.remote_busy && !self.folder_input_draft.trim().is_empty())
                    .then_some(Message::AddRemoteFolderManual),
            )
            .padding([6, 12])
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if hovered {
                        bg_hover
                    } else {
                        bg_composer
                    })),
                    text_color: text_primary,
                    border: Border {
                        radius: 9.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    ..button::Style::default()
                }
            });
        folders_col = folders_col.push(
            row![folder_input, add_folder_btn]
                .spacing(6)
                .align_y(Alignment::Center),
        );
        local_col = local_col.push(folders_col);

        local_col = local_col.push(self.view_settings_remote_mcp_and_log());
        let local_remote_card = container(local_col)
            .padding(14)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_chip)),
                border: Border {
                    radius: 14.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            });

        local_remote_card.into()
    }
}
