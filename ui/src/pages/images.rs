#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    /// Image studio view (1:1 with official app): centered header + rounded composer + 2-part ratio/style pill + 5 template cards.
    pub(crate) fn view_images(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let is_dark = pal.is_dark;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let bg_thought = pal.bg_thought;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;

        let header = column![
            container(Icon::Image.view(24.0, accent))
                .width(Length::Fixed(44.0))
                .height(Length::Fixed(44.0))
                .center(Length::Fixed(44.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(accent_soft)),
                    border: Border {
                        radius: 14.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }),
            text(t(loc, "Create image"))
                .size(28)
                .font(font_semibold())
                .color(text_strong),
            text(t(
                loc,
                "Try a template or describe your idea in chat. Powered by Nano Banana.",
            ))
            .size(13)
            .color(text_secondary),
        ]
        .spacing(8)
        .align_x(Alignment::Center);

        let prompt_in = text_input(t(loc, "Describe your image"), &self.image_prompt_draft)
            .on_input(Message::ImagePromptChanged)
            .on_submit(Message::GenerateImagePrompt)
            .size(14.5)
            .padding([8, 6])
            .style(move |_, _| text_input::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: Border::default(),
                icon: text_muted,
                placeholder: text_muted,
                value: text_primary,
                selection: accent_soft,
            });

        let model_label = self
            .selected_model()
            .map(|m| m.pill_label().to_string())
            .unwrap_or_else(|| t(loc, "Auto").into());

        let send_bg = mix(bg_composer, accent, if is_dark { 0.30 } else { 0.22 });
        let send_bg_hover = mix(bg_composer, accent, if is_dark { 0.42 } else { 0.34 });

        let middle_bar = row![
            button(container(Icon::Plus.view(18.0, text_primary)).center(Fill))
                .on_press(Message::OpenFilePicker)
                .padding(0)
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(32.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 16.0)),
            container(
                row![
                    Icon::Image.view(14.0, text_primary),
                    text(t(loc, "Image"))
                        .size(12.5)
                        .font(font_medium())
                        .color(text_primary),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([6, 12])
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_chip)),
                border: Border {
                    radius: 16.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            }),
            space::horizontal(),
            text(model_label).size(12.5).font(font_medium()).color(text_secondary),
            button(container(Icon::ArrowUp.view(16.0, text_strong)).center(Fill))
                .on_press(Message::GenerateImagePrompt)
                .padding(0)
                .width(Length::Fixed(34.0))
                .height(Length::Fixed(34.0))
                .style(move |_, status| {
                    let h = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if h { send_bg_hover } else { send_bg })),
                        text_color: text_strong,
                        border: Border {
                            radius: 17.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        // Official 2-part pill button: [ Aspect ratio: 1:1 ⌄ ] [ Style: Bento ⌄ ]
        let pill_btn = |label: String, active: bool, msg: Message| {
            button(
                row![
                    space::horizontal(),
                    text(label)
                        .size(12.5)
                        .font(font_medium())
                        .color(if active { accent } else { text_primary }),
                    if active {
                        Icon::ChevronUp.view(14.0, accent)
                    } else {
                        Icon::ChevronDown.view(14.0, text_secondary)
                    },
                    space::horizontal(),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(msg)
            .padding([8, 12])
            .width(Fill)
            .style(move |_, status| {
                let h = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if active {
                        accent_soft
                    } else if h {
                        bg_hover
                    } else {
                        Color::TRANSPARENT
                    })),
                    text_color: text_primary,
                    border: Border {
                        radius: 18.0.into(),
                        width: 1.0,
                        color: if active { accent } else { border_subtle },
                    },
                    ..button::Style::default()
                }
            })
        };

        let aspect_label = format!("{}: {}", t(loc, "Aspect ratio"), self.image_aspect);
        let style_label = format!("{}: {}", t(loc, "Style"), t(loc, &self.image_style));
        let split_pills = row![
            pill_btn(aspect_label, self.image_aspect_open, Message::ToggleImageAspectMenu),
            pill_btn(style_label, self.image_style_open, Message::ToggleImageStyleMenu),
        ]
        .spacing(8)
        .width(Fill);

        let mut composer_col = column![prompt_in, middle_bar, split_pills].spacing(10);

        if self.image_aspect_open {
            let mut opts = row![].spacing(6).align_y(Alignment::Center);
            for a in ["1:1", "16:9", "9:16", "4:3"] {
                let active = self.image_aspect == a;
                opts = opts.push(
                    button(
                        text(a)
                            .size(12)
                            .font(if active { font_medium() } else { font_regular() })
                            .color(if active { accent } else { text_primary }),
                    )
                    .on_press(Message::SetImageAspect(a.into()))
                    .padding([5, 12])
                    .style(move |_, status| {
                        let h = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if active {
                                accent_soft
                            } else if h {
                                bg_hover
                            } else {
                                bg_chip
                            })),
                            text_color: text_primary,
                            border: Border {
                                radius: 14.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }
                    }),
                );
            }
            composer_col = composer_col.push(opts);
        }

        if self.image_style_open {
            let mut opts = row![].spacing(6).align_y(Alignment::Center);
            for s in ["Bento", "Pastel", "Blooming", "Painted", "Clay"] {
                let active = self.image_style == s;
                opts = opts.push(
                    button(
                        text(t(loc, s))
                            .size(12)
                            .font(if active { font_medium() } else { font_regular() })
                            .color(if active { accent } else { text_primary }),
                    )
                    .on_press(Message::SetImageStyle(s.into()))
                    .padding([5, 11])
                    .style(move |_, status| {
                        let h = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if active {
                                accent_soft
                            } else if h {
                                bg_hover
                            } else {
                                bg_chip
                            })),
                            text_color: text_primary,
                            border: Border {
                                radius: 14.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }
                    }),
                );
            }
            composer_col = composer_col.push(opts);
        }

        let shadow_alpha = if is_dark { 0.34 } else { 0.07 };
        let studio_card = container(composer_col)
            .padding(Padding {
                top: 14.0,
                right: 16.0,
                bottom: 14.0,
                left: 16.0,
            })
            .max_width(WELCOME_MAX_WIDTH)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_composer)),
                border: Border {
                    radius: 24.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, shadow_alpha),
                    offset: Vector::new(0.0, 4.0),
                    blur_radius: 20.0,
                },
                ..container::Style::default()
            });

        // Bottom 5 template cards (official rounded thumbnail row)
        let templates = [
            ("Bento", Color::from_rgb(0.95, 0.80, 0.46)),
            ("Pastel", Color::from_rgb(0.86, 0.76, 0.96)),
            ("Blooming", Color::from_rgb(0.96, 0.74, 0.80)),
            ("Painted", Color::from_rgb(0.56, 0.78, 0.95)),
            ("Clay", Color::from_rgb(0.64, 0.86, 0.74)),
        ];

        let mut tpl_row = row![].spacing(10).width(Fill);
        for (style_name, swatch) in templates {
            let active = self.image_style == style_name;
            tpl_row = tpl_row.push(
                button(
                    column![
                        container(
                            container(Icon::Sparkle.view(20.0, Color::from_rgba(1.0, 1.0, 1.0, 0.92)))
                                .center(Fill),
                        )
                        .width(Fill)
                        .height(Length::Fixed(86.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(swatch)),
                            border: Border {
                                radius: 14.0.into(),
                                width: if active { 2.0 } else { 0.0 },
                                color: accent,
                            },
                            ..container::Style::default()
                        }),
                        text(t(loc, style_name))
                            .size(12.5)
                            .font(if active { font_semibold() } else { font_medium() })
                            .color(if active { accent } else { text_primary }),
                    ]
                    .spacing(6)
                    .align_x(Alignment::Center),
                )
                .on_press(Message::SetImageStyle(style_name.into()))
                .padding(4)
                .width(Fill)
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 16.0)),
            );
        }

        // Recently generated server images (4-column thumbnails)
        let recent_imgs: Vec<_> = self
            .library_items
            .iter()
            .filter(|it| it.kind == "image")
            .take(8)
            .collect();

        let mut page = column![
            space::vertical().height(Length::Fixed(18.0)),
            header,
            studio_card,
            container(tpl_row).max_width(WELCOME_MAX_WIDTH).width(Fill),
        ]
        .spacing(20)
        .align_x(Alignment::Center)
        .width(Fill);

        if !recent_imgs.is_empty() {
            let mut recent_col = column![
                text(t(loc, "Recently generated images"))
                    .size(14.5)
                    .font(font_semibold())
                    .color(text_strong),
            ]
            .spacing(10)
            .width(Fill);

            for (chunk_idx, chunk) in recent_imgs.chunks(4).enumerate() {
                let mut r = row![].spacing(8).width(Fill);
                for (item_idx, it) in chunk.iter().enumerate() {
                    let tile_stagger = ((chunk_idx * 4 + item_idx) % 8) as f32 * 0.04;
                    let preview_el: Element<'_, Message> = if let Some(h) =
                        self.library_image_cache.get(&it.id)
                    {
                        image(h.clone())
                            .width(Fill)
                            .height(Length::Fixed(130.0))
                            .content_fit(ContentFit::Cover)
                            .into()
                    } else if self.failed_image_keys.contains(&it.id) {
                        container(
                            button(text(t(loc, "Retry")).size(11.5).color(accent))
                                .on_press(Message::RetryImageLoad(it.id.clone(), it.url.clone()))
                                .padding([4, 9])
                                .style(move |_, status| {
                                    ghost_btn_style(status, bg_hover, accent, 8.0)
                                }),
                        )
                        .width(Fill)
                        .height(Length::Fixed(130.0))
                        .center(Fill)
                        .into()
                    } else if self.inflight_image_keys.contains(&it.id) {
                        crate::loading::image_tile(pal, self.loading_phase, tile_stagger, 130.0, 0.0)
                    } else {
                        container(Icon::Image.view(20.0, text_muted))
                            .width(Fill)
                            .height(Length::Fixed(130.0))
                            .center(Fill)
                            .into()
                    };
                    let tile = container(preview_el)
                        .clip(true)
                        .width(Fill)
                        .height(Length::Fixed(130.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(bg_thought)),
                            border: Border {
                                radius: 12.0.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        });
                    r = r.push(
                        button(tile)
                            .on_press_maybe((!it.conversation_id.is_empty()).then(|| {
                                Message::SelectConversation(
                                    it.conversation_id.clone(),
                                    it.title.clone(),
                                )
                            }))
                            .padding(0)
                            .width(Fill)
                            .style(|_, _| button::Style::default()),
                    );
                }
                for _ in chunk.len()..4 {
                    r = r.push(space::horizontal().width(Fill));
                }
                recent_col = recent_col.push(r);
            }
            page = page.push(
                container(recent_col)
                    .max_width(CONTENT_MAX_WIDTH)
                    .width(Fill),
            );
        }

        self.wrap_section_page(page)
    }

}
