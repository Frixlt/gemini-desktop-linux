#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_accounts_card(&self, bg_chip: Color) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let accent_fg = pal.accent_fg;

        let mut col = column![
            row![
                text(t(loc, "Accounts & Sessions"))
                    .size(13.5)
                    .font(font_semibold())
                    .color(text_strong),
                space::horizontal(),
                button(
                    row![
                        Icon::Refresh.view(12.5, text_secondary),
                        text(t(loc, "Sync")).size(11.5).color(text_secondary),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::RefreshAccounts)
                .padding([3, 8])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(8);

        for acc in &self.accounts {
            let primary_label = if !acc.email.is_empty() {
                acc.email.clone()
            } else if !acc.name.is_empty() {
                acc.name.clone()
            } else {
                acc.profile.clone()
            };
            let meta_label = if !acc.name.is_empty() && !acc.email.is_empty() {
                format!("{} · {}", acc.name, acc.profile)
            } else if !acc.logged_in {
                format!("{} · {}", acc.profile, t(loc, "Sign in required"))
            } else {
                acc.profile.clone()
            };

            let mut actions = row![].spacing(6).align_y(Alignment::Center);
            if acc.active {
                actions = actions.push(
                    container(
                        text(t(loc, "Current"))
                            .size(11)
                            .font(font_medium())
                            .color(accent),
                    )
                    .padding([3, 8])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(accent_soft)),
                        border: Border {
                            radius: 8.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }),
                );
            } else if !acc.logged_in {
                let prof = acc.profile.clone();
                actions = actions.push(
                    button(
                        text(t(loc, "Sign in"))
                            .size(11.5)
                            .font(font_medium())
                            .color(accent_fg),
                    )
                    .on_press_maybe(if self.account_action_busy {
                        None
                    } else {
                        Some(Message::LoginAccount(prof))
                    })
                    .padding([4, 10])
                    .style(move |_, _| button::Style {
                        background: Some(Background::Color(accent)),
                        text_color: accent_fg,
                        border: Border {
                            radius: 8.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }),
                );
            } else {
                let prof_sw = acc.profile.clone();
                actions = actions.push(
                    button(text(t(loc, "Switch")).size(11.5).color(text_primary))
                        .on_press_maybe(if self.account_action_busy {
                            None
                        } else {
                            Some(Message::SwitchAccount(prof_sw))
                        })
                        .padding([4, 10])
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
                                    radius: 8.0.into(),
                                    width: 1.0,
                                    color: border_subtle,
                                },
                                ..button::Style::default()
                            }
                        }),
                );
            }

            let prof_win = acc.profile.clone();
            actions = actions.push(
                button(text(t(loc, "Open in new window")).size(11.5).color(text_secondary))
                    .on_press_maybe(if self.account_action_busy {
                        None
                    } else {
                        Some(Message::OpenAccountWindow(prof_win))
                    })
                    .padding([4, 9])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
            );

            let row_card = container(
                row![
                    column![
                        text(primary_label)
                            .size(12.5)
                            .font(font_medium())
                            .color(text_strong),
                        text(meta_label).size(11).color(text_muted),
                    ]
                    .spacing(2),
                    space::horizontal(),
                    actions,
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([8, 10])
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_composer)),
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..container::Style::default()
            });
            col = col.push(row_card);
        }

        let add_row = row![
            text_input(
                t(loc, "Profile name (e.g. work, 2)"),
                &self.new_account_profile_draft,
            )
            .on_input(Message::NewAccountProfileChanged)
            .on_submit(Message::AddAndLoginAccount)
            .size(12.5)
            .padding([7, 10])
            .width(Fill)
            .style(move |_, _| text_input::Style {
                background: Background::Color(bg_composer),
                border: Border {
                    radius: 9.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                icon: text_secondary,
                placeholder: text_muted,
                value: text_primary,
                selection: accent_soft,
            }),
            button(
                row![
                    Icon::Plus.view(13.0, accent_fg),
                    text(t(loc, "Add account"))
                        .size(12)
                        .font(font_medium())
                        .color(accent_fg),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press_maybe(if self.account_action_busy {
                None
            } else {
                Some(Message::AddAndLoginAccount)
            })
            .padding([7, 12])
            .style(move |_, _| button::Style {
                background: Some(Background::Color(accent)),
                text_color: accent_fg,
                border: Border {
                    radius: 9.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        col = col.push(add_row);

        container(col)
            .padding(14)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_chip)),
                border: Border {
                    radius: 14.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into()
    }

    /// Browser automation settings card: preferred browser (Auto / Zen / Firefox / Chrome / Chromium / Brave) + permissions.
    pub(super) fn view_browser_card(&self, bg_chip: Color) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let success = pal.success;

        let active_perm = if self.browser_settings.permission.is_empty() {
            "always"
        } else {
            self.browser_settings.permission.as_str()
        };
        let active_browser = self.browser_settings.preferred_browser.trim();

        let perm_row = [
            ("always", t(loc, "Always allow")),
            ("ask", t(loc, "Ask every time")),
            ("disabled", t(loc, "Disabled")),
        ]
        .into_iter()
        .fold(row![].spacing(6).align_y(Alignment::Center), |r, (val, lbl)| {
            let selected = active_perm.eq_ignore_ascii_case(val);
            let val_owned = val.to_string();
            r.push(
                button(
                    text(lbl)
                        .size(12)
                        .font(if selected { font_semibold() } else { font_regular() })
                        .color(if selected { accent } else { text_primary }),
                )
                .on_press(Message::SetBrowserPermission(val_owned))
                .padding([5, 11])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if selected {
                            accent_soft
                        } else if hovered {
                            bg_hover
                        } else {
                            bg_composer
                        })),
                        text_color: if selected { accent } else { text_primary },
                        border: Border {
                            radius: 9.0.into(),
                            width: 1.0,
                            color: if selected { accent } else { border_subtle },
                        },
                        ..button::Style::default()
                    }
                }),
            )
        });

        let mut browser_entries: Vec<(String, String, bool)> = vec![(
            String::new(),
            t(loc, "Auto (system default)").to_string(),
            true,
        )];
        if self.browser_settings.detected_browsers.is_empty() {
            for (id, name) in [
                ("zen", "Zen Browser"),
                ("firefox", "Firefox"),
                ("chrome", "Google Chrome"),
                ("chromium", "Chromium"),
                ("brave", "Brave"),
            ] {
                browser_entries.push((id.to_string(), name.to_string(), true));
            }
        } else {
            for b in &self.browser_settings.detected_browsers {
                browser_entries.push((b.id.clone(), b.name.clone(), b.installed));
            }
        }

        let mut rows_col = column![].spacing(6);
        for chunk in browser_entries.chunks(3) {
            let mut r = row![].spacing(6).align_y(Alignment::Center);
            for (id, name, installed) in chunk {
                let selected = if id.is_empty() {
                    active_browser.is_empty() || active_browser.eq_ignore_ascii_case("auto")
                } else {
                    active_browser.eq_ignore_ascii_case(id)
                };
                let id_owned = id.clone();
                let dot_color = if id.is_empty() {
                    accent
                } else if *installed {
                    success
                } else {
                    text_muted
                };
                let label_color = if selected {
                    accent
                } else if *installed {
                    text_primary
                } else {
                    text_muted
                };
                let pill_label = if !id.is_empty() && !*installed {
                    format!("{name} ({})", t(loc, "Not installed"))
                } else {
                    name.clone()
                };
                r = r.push(
                    button(
                        row![
                            container(space::horizontal())
                                .width(Length::Fixed(6.0))
                                .height(Length::Fixed(6.0))
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(dot_color)),
                                    border: Border {
                                        radius: 3.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                            text(pill_label)
                                .size(12)
                                .font(if selected { font_semibold() } else { font_regular() })
                                .color(label_color),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::SetPreferredBrowser(id_owned))
                    .padding([5, 10])
                    .style(move |_, status| {
                        let hovered = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if selected {
                                accent_soft
                            } else if hovered {
                                bg_hover
                            } else {
                                bg_composer
                            })),
                            text_color: label_color,
                            border: Border {
                                radius: 9.0.into(),
                                width: 1.0,
                                color: if selected { accent } else { border_subtle },
                            },
                            ..button::Style::default()
                        }
                    }),
                );
            }
            rows_col = rows_col.push(r);
        }

        let col = column![
            text(t(loc, "Browser"))
                .size(14)
                .font(font_semibold())
                .color(text_strong),
            text(t(
                loc,
                "Choose which browser Gemini launches for web tasks (Chrome, Firefox, Zen, etc.).",
            ))
            .size(11.5)
            .color(text_secondary),
            text(t(loc, "Preferred browser"))
                .size(12)
                .font(font_medium())
                .color(text_strong),
            rows_col,
            text(t(loc, "Browser permissions"))
                .size(12)
                .font(font_medium())
                .color(text_strong),
            text(t(
                loc,
                "Choose whether Gemini should ask before opening the browser for tasks.",
            ))
            .size(11)
            .color(text_muted),
            perm_row,
        ]
        .spacing(8);

        container(col)
            .padding(14)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_chip)),
                border: Border {
                    radius: 14.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into()
    }

}
