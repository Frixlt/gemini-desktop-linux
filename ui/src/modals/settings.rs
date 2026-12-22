#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(crate) fn view_settings_modal(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_popover = pal.bg_popover;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let success = pal.success;

        let backdrop = mouse_area(
            container(space::horizontal())
                .width(Fill)
                .height(Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.28))),
                    ..container::Style::default()
                }),
        )
        .on_press(Message::CloseSettingsModal);

        let header = row![
            text(t(loc, "Settings"))
                .size(18)
                .font(font_semibold())
                .color(text_strong),
            space::horizontal(),
            button(
                row![
                    Icon::Refresh.view(13.5, text_secondary),
                    text(t(loc, "Sync")).size(12).color(text_secondary),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press(Message::RefreshAll)
            .padding([5, 10])
            .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 10.0)),
            button(container(Icon::Close.view(15.0, text_secondary)).center(Fill))
                .on_press(Message::CloseSettingsModal)
                .padding(0)
                .width(Length::Fixed(30.0))
                .height(Length::Fixed(30.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 15.0)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let profile_card = container(
            row![
                column![
                    row![
                        text(if self.profile.name.is_empty() {
                            t(loc, "Google Account")
                        } else {
                            self.profile.name.as_str()
                        })
                        .size(15)
                        .font(font_semibold())
                        .color(text_strong),
                        if !self.profile.tier.is_empty() {
                            Element::from(
                                container(
                                    text(&self.profile.tier)
                                        .size(11)
                                        .font(font_medium())
                                        .color(accent),
                                )
                                .padding([2, 8])
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(accent_soft)),
                                    border: Border {
                                        radius: 10.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                            )
                        } else {
                            Element::from(space::horizontal().width(Length::Fixed(1.0)))
                        },
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(&self.profile.email).size(12.5).color(text_secondary),
                    // In manual mode the theme name (e.g. "Dark (manual)") already includes the mode, so do not append it again.
                    text(if self.theme_mode == ThemeMode::System {
                        format!(
                            "{}: {} ({})",
                            t(loc, "Theme"),
                            self.palette.display_name(loc),
                            self.theme_mode.label_for(loc)
                        )
                    } else {
                        format!("{}: {}", t(loc, "Theme"), self.palette.display_name(loc))
                    })
                    .size(12)
                    .color(text_muted),
                ]
                .spacing(4),
            ]
            .align_y(Alignment::Center),
        )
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

        let prefs_card = self.view_settings_prefs_card();
        let usage_card = self.view_settings_usage_card();
        let local_remote_card = self.view_settings_remote_card();
        let rs = &self.remote_status;

        let mut dev_col = column![
            text(t(loc, "Remote control on this PC"))
                .size(13)
                .font(font_semibold())
                .color(text_strong),
            local_remote_card,
        ]
        .spacing(8);

        let other_devices: Vec<&RegisteredDevice> = self
            .devices
            .iter()
            .filter(|d| {
                rs.device_id.is_empty() || !d.device_id.eq_ignore_ascii_case(&rs.device_id)
            })
            .collect();
        if !other_devices.is_empty() {
            dev_col = dev_col.push(
                text(t(loc, "Other registered devices"))
                    .size(13)
                    .font(font_semibold())
                    .color(text_strong),
            );
            for d in other_devices {
                let status_col = if d.remote_enabled { success } else { text_muted };
                let folders = d
                    .folders
                    .as_ref()
                    .map(|f| f.join(", "))
                    .unwrap_or_default();
                let mut info = column![
                    row![
                        Icon::Laptop.view(14.5, text_secondary),
                        text(&d.device_name)
                            .size(13)
                            .font(font_medium())
                            .color(text_strong),
                        text(if d.remote_enabled {
                            match loc {
                                Locale::Ko => crate::i18n::ko_fmt1("remote_active_tools", &d.tool_count.to_string()),
                                Locale::En => format!("Remote active · {} tools", d.tool_count),
                                Locale::Ja => format!("リモート有効 · ツール {}件", d.tool_count),
                                Locale::Zh => format!("远程已启用 · {} 个工具", d.tool_count),
                                Locale::Ru => format!("Удалённый доступ активен · инструментов: {}", d.tool_count),
                            }
                        } else {
                            t(loc, "Idle").into()
                        })
                        .size(11.5)
                        .color(status_col),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                ]
                .spacing(2);
                if !folders.is_empty() {
                    info = info.push(
                        text(format!("{}: {folders}", t(loc, "Allowed folders")))
                            .size(11.5)
                            .color(text_muted),
                    );
                }
                dev_col = dev_col.push(
                    container(info)
                        .padding([10, 12])
                        .width(Fill)
                        .style(move |_| container::Style {
                            background: Some(Background::Color(bg_chip)),
                            border: Border {
                                radius: 12.0.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        }),
                );
            }
        }

        let shortcuts = container(
            column![
                text(t(loc, "Keyboard shortcuts"))
                    .size(13)
                    .font(font_semibold())
                    .color(text_strong),
                text(t(
                    loc,
                    "Ctrl+N New chat   ·   Ctrl+K Search   ·   Ctrl+B Sidebar   ·   Esc Close/Stop",
                ))
                    .size(12)
                    .color(text_secondary),
            ]
            .spacing(5),
        )
        .padding([10, 12])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_chip)),
            border: Border {
                radius: 12.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });

        let accounts_card = self.view_accounts_card(bg_chip);
        let browser_card = self.view_browser_card(bg_chip);
        let proxy_card = self.view_proxy_card(bg_chip);
        let skills_card = self.view_server_skills_card(bg_chip);
        let import_card = self.view_import_memory_card(bg_chip);
        let settings_scroll_height = (self.window_height - 180.0).clamp(240.0, 740.0);
        let modal_scroll = scrollable(
            column![
                profile_card,
                accounts_card,
                browser_card,
                proxy_card,
                usage_card,
                prefs_card,
                self.view_computer_use_settings(),
                skills_card,
                import_card,
                dev_col,
                shortcuts
            ]
                .spacing(14)
                .padding(Padding {
                    top: 0.0,
                    right: 6.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
        )
        .height(Length::Fixed(settings_scroll_height))
        .width(Fill)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::default().width(4).scroller_width(4),
        ))
        .style(move |_, status| AppTheme::subtle_scrollable_style_with_fg(text_primary, status));

        let card = container(column![header, modal_scroll].spacing(14))
            .width(Length::Fixed(580.0))
            .padding(18)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_popover)),
                border: Border {
                    radius: 20.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.24),
                    offset: Vector::new(0.0, 12.0),
                    blur_radius: 36.0,
                },
                ..container::Style::default()
            });

        stack![backdrop, container(card).center(Fill)]
            .width(Fill)
            .height(Fill)
            .into()
    }

}
