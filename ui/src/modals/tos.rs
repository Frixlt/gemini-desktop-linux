#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(crate) fn view_tos_modal(&self) -> Element<'_, Message> {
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
        let danger = pal.danger;

        let backdrop = mouse_area(
            container(space::horizontal())
                .width(Fill)
                .height(Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.45))),
                    ..container::Style::default()
                }),
        )
        .on_press(Message::DismissTosModal);

        let version_no = self
            .tos_data
            .as_ref()
            .map(|d| {
                if d.tos_version_no > 0 {
                    d.tos_version_no
                } else {
                    d.tos_version as i64
                }
            })
            .unwrap_or(0);

        let server_tos = self.tos_data.as_ref().and_then(|d| d.tos_data.as_ref());
        let modal_title = server_tos
            .map(|td| td.title.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| t(loc, "Gemini Terms of Service"));

        let mut header_row = row![
            text(modal_title)
                .size(18)
                .font(font_semibold())
                .color(text_strong),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        if version_no > 0 {
            header_row = header_row.push(
                container(
                    text(format!("v{version_no}"))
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
            );
        }

        header_row = header_row.push(space::horizontal()).push(
            button(container(Icon::Close.view(15.0, text_secondary)).center(Fill))
                .on_press_maybe((!self.tos_accepting).then_some(Message::DismissTosModal))
                .padding(0)
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(28.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 14.0)),
        );

        let mut body_col = column![
            text(t(loc, "Please review and accept the Terms of Service for Gemini to continue."))
                .size(13)
                .color(text_secondary),
        ]
        .spacing(12)
        .width(Fill);

        if self.tos_loading {
            body_col = body_col.push(
                container(
                    text(t(loc, "Loading Terms of Service..."))
                        .size(13)
                        .color(text_muted),
                )
                .padding([16, 0]),
            );
        } else {
            let mut has_server_copy = false;
            if let Some(td) = server_tos {
                if !td.title_paragraph.is_empty() {
                    has_server_copy = true;
                    body_col = body_col.push(
                        text(&td.title_paragraph)
                            .size(13)
                            .color(text_primary),
                    );
                }
                for sec in &td.sections {
                    has_server_copy = true;
                    let mut sec_col = column![].spacing(6).width(Fill);
                    if !sec.heading.is_empty() {
                        sec_col = sec_col.push(
                            text(&sec.heading)
                                .size(14)
                                .font(font_semibold())
                                .color(text_strong),
                        );
                    }
                    for para in &sec.paragraphs {
                        sec_col = sec_col.push(text(para).size(13).color(text_primary));
                    }
                    body_col = body_col.push(
                        container(sec_col)
                            .width(Fill)
                            .padding(12)
                            .style(move |_| container::Style {
                                background: Some(Background::Color(bg_chip)),
                                border: Border {
                                    radius: 12.0.into(),
                                    width: 1.0,
                                    color: border_subtle,
                                },
                                ..container::Style::default()
                            }),
                    );
                }
                if !td.short_form_tos_text.is_empty() {
                    has_server_copy = true;
                    body_col = body_col.push(
                        text(&td.short_form_tos_text)
                            .size(12)
                            .color(text_secondary),
                    );
                }
            }

            if !has_server_copy {
                body_col = body_col.push(
                    container(
                        text(t(
                            loc,
                            "Gemini is AI and can make mistakes, including about people. Depending on your settings, your chats and related data may be saved in Gemini History and used to improve Google services and train generative AI models. Review the Google Terms of Service, Generative AI Prohibited Use Policy, and Gemini Apps Privacy Notice below before continuing.",
                        ))
                        .size(13)
                        .color(text_primary),
                    )
                    .width(Fill)
                    .padding(12)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_chip)),
                        border: Border {
                            radius: 12.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
                );
            }
        }

        let privacy_url = server_tos
            .map(|td| td.robin_privacy_url.as_str())
            .filter(|u| !u.is_empty())
            .unwrap_or("https://support.google.com/gemini?p=privacy_notice")
            .to_string();

        let links_row = row![
            button(
                text(t(loc, "Google Terms of Service"))
                    .size(12)
                    .font(font_medium())
                    .color(accent),
            )
            .on_press(Message::OpenExternalUrl(
                "https://policies.google.com/terms".into(),
            ))
            .padding([4, 8])
            .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 8.0)),
            button(
                text(t(loc, "Generative AI Prohibited Use Policy"))
                    .size(12)
                    .font(font_medium())
                    .color(accent),
            )
            .on_press(Message::OpenExternalUrl(
                "https://policies.google.com/terms/generative-ai/use-policy".into(),
            ))
            .padding([4, 8])
            .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 8.0)),
            button(
                text(t(loc, "Gemini Apps Privacy Notice"))
                    .size(12)
                    .font(font_medium())
                    .color(accent),
            )
            .on_press(Message::OpenExternalUrl(privacy_url))
            .padding([4, 8])
            .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 8.0)),
        ]
        .spacing(6)
        .wrap();

        body_col = body_col.push(links_row);

        if let Some(err) = &self.tos_error {
            body_col = body_col.push(
                container(text(err).size(12).color(danger))
                    .width(Fill)
                    .padding([8, 10])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(Color::from_rgba(
                            danger.r, danger.g, danger.b, 0.10,
                        ))),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: Color::from_rgba(danger.r, danger.g, danger.b, 0.30),
                        },
                        ..container::Style::default()
                    }),
            );
        }

        let scroll_body = scrollable(body_col)
            .width(Fill)
            .height(Length::Shrink);

        let accept_label = if self.tos_accepting {
            t(loc, "Accepting...")
        } else {
            t(loc, "Accept")
        };

        let mut footer_row = row![].spacing(8).align_y(Alignment::Center);
        if self.tos_error.is_some() && !self.tos_loading {
            footer_row = footer_row.push(
                button(
                    text(t(loc, "Retry"))
                        .size(13)
                        .font(font_medium())
                        .color(text_secondary),
                )
                .on_press_maybe((!self.tos_accepting).then_some(Message::ReloadTos))
                .padding([8, 14])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 10.0)),
            );
        }

        footer_row = footer_row
            .push(space::horizontal())
            .push(
                button(
                    text(t(loc, "Close"))
                        .size(13)
                        .font(font_medium())
                        .color(text_secondary),
                )
                .on_press_maybe((!self.tos_accepting).then_some(Message::DismissTosModal))
                .padding([8, 16])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 10.0)),
            )
            .push(
                button(
                    text(accept_label)
                        .size(13)
                        .font(font_semibold())
                        .color(Color::WHITE),
                )
                .on_press_maybe((!self.tos_accepting).then_some(Message::AcceptTos))
                .padding([8, 20])
                .style(move |_, status| {
                    let bg = match status {
                        button::Status::Disabled => Color::from_rgba(accent.r, accent.g, accent.b, 0.45),
                        button::Status::Hovered => Color::from_rgba(accent.r, accent.g, accent.b, 0.88),
                        button::Status::Pressed => Color::from_rgba(accent.r, accent.g, accent.b, 0.78),
                        _ => accent,
                    };
                    button::Style {
                        background: Some(Background::Color(bg)),
                        text_color: Color::WHITE,
                        border: Border {
                            radius: 10.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }),
            );

        let card = container(
            column![
                header_row,
                container(scroll_body).max_height(420.0).width(Fill),
                footer_row,
            ]
            .spacing(14),
        )
        .width(Length::Fixed(580.0))
        .padding(20)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_popover)),
            border: Border {
                radius: 18.0.into(),
                width: 1.0,
                color: border_subtle,
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.28),
                offset: Vector::new(0.0, 12.0),
                blur_radius: 34.0,
            },
            ..container::Style::default()
        });

        stack![backdrop, container(card).center(Fill)]
            .width(Fill)
            .height(Fill)
            .into()
    }

}
