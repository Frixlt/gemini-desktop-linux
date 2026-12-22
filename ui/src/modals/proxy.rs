#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_proxy_card(&self, bg_chip: Color) -> Element<'_, Message> {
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
        let success = pal.success;
        let danger = pal.danger;

        let enabled = self.proxy_enabled;
        let toggle_btn = button(
            text(if enabled { "ON" } else { "OFF" })
                .size(11.5)
                .font(font_semibold())
                .color(if enabled { accent_fg } else { text_secondary }),
        )
        .on_press(Message::ToggleProxyEnabled)
        .padding([4, 12])
        .style(move |_, _| button::Style {
            background: Some(Background::Color(if enabled {
                accent
            } else {
                bg_composer
            })),
            text_color: if enabled { accent_fg } else { text_secondary },
            border: Border {
                radius: 12.0.into(),
                width: 1.0,
                color: if enabled { accent } else { border_subtle },
            },
            ..button::Style::default()
        });

        let scheme_chip = |scheme: &'static str| {
            let active = self
                .proxy_url_draft
                .trim()
                .to_ascii_lowercase()
                .starts_with(&format!("{scheme}://"));
            button(
                text(scheme.to_ascii_uppercase())
                    .size(11)
                    .font(if active { font_semibold() } else { font_regular() })
                    .color(if active { accent } else { text_secondary }),
            )
            .on_press(Message::SetProxyScheme(scheme))
            .padding([3, 9])
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if active {
                        accent_soft
                    } else if hovered {
                        bg_hover
                    } else {
                        bg_composer
                    })),
                    text_color: if active { accent } else { text_secondary },
                    border: Border {
                        radius: 8.0.into(),
                        width: 1.0,
                        color: if active { accent } else { border_subtle },
                    },
                    ..button::Style::default()
                }
            })
        };

        let mut col = column![
            row![
                column![
                    text(t(loc, "Proxy settings"))
                        .size(13.5)
                        .font(font_semibold())
                        .color(text_strong),
                    text(t(loc, "Enable native proxy"))
                        .size(11.5)
                        .color(text_secondary),
                ]
                .spacing(2),
                space::horizontal(),
                toggle_btn,
            ]
            .align_y(Alignment::Center),
            row![
                scheme_chip("socks5h"),
                scheme_chip("socks5"),
                scheme_chip("http"),
                scheme_chip("https"),
            ]
            .spacing(6),
            text(t(loc, "Proxy URL")).size(11.5).color(text_secondary),
            text_input(
                "socks5h://127.0.0.1:1080",
                &self.proxy_url_draft,
            )
            .on_input(Message::ProxyUrlChanged)
            .on_submit(Message::SaveProxyConfig)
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
            text(t(loc, "Bypass list (No Proxy)"))
                .size(11.5)
                .color(text_secondary),
            text_input("localhost,127.0.0.1", &self.proxy_no_proxy_draft)
                .on_input(Message::ProxyNoProxyChanged)
                .on_submit(Message::SaveProxyConfig)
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
        ]
        .spacing(7);

        if !self.proxy_env_hint.is_empty() && !self.proxy_enabled {
            col = col.push(
                text(format!(
                    "{}: {}",
                    t(loc, "Env proxy"),
                    self.proxy_env_hint
                ))
                .size(11)
                .color(text_muted),
            );
        }

        if let Some((ok, msg)) = &self.proxy_test_status {
            col = col.push(
                text(msg.as_str())
                    .size(11.5)
                    .font(font_medium())
                    .color(if *ok { success } else { danger }),
            );
        }

        let action_row = row![
            button(
                text(if self.proxy_testing {
                    t(loc, "Testing...")
                } else {
                    t(loc, "Test connection")
                })
                .size(12)
                .color(text_primary),
            )
            .on_press_maybe(if self.proxy_testing {
                None
            } else {
                Some(Message::TestProxyConfig)
            })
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
            }),
            space::horizontal(),
            button(
                text(if self.proxy_saving {
                    t(loc, "Saving...")
                } else {
                    t(loc, "Save")
                })
                .size(12)
                .font(font_medium())
                .color(accent_fg),
            )
            .on_press_maybe(if self.proxy_saving {
                None
            } else {
                Some(Message::SaveProxyConfig)
            })
            .padding([6, 16])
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

        col = col.push(action_row);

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
