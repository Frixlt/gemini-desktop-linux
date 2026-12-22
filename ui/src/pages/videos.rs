#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    /// Video studio page (1:1 with official app): top 5 category pills + 3-column visual cards + bottom floating composer (3-part pill).
    pub(crate) fn view_videos(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let is_dark = pal.is_dark;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;

        // 1. Top centered 5 category pills (All | Style | GIF | Celebrations | Creators)
        let cat_pill = |code: &'static str, label: &'static str| {
            let active = self.video_category == code;
            button(
                text(label)
                    .size(13)
                    .font(if active { font_medium() } else { font_regular() })
                    .color(if active { accent } else { text_primary }),
            )
            .on_press(Message::SetVideoCategory(code.into()))
            .padding([7, 15])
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
                    text_color: if active { accent } else { text_primary },
                    border: Border {
                        radius: 18.0.into(),
                        ..Border::default()
                    },
                    ..button::Style::default()
                }
            })
        };

        let cat_row = row![
            cat_pill("all", t(loc, "All")),
            cat_pill("style", t(loc, "Styles")),
            cat_pill("gif", "GIF"),
            cat_pill("celebrate", t(loc, "Celebrations")),
            cat_pill("creator", t(loc, "Creators")),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        // 2. 3-column large rounded visual template card grid
        let templates: [(&'static str, &'static str, &'static str, Color); 6] = [
            (
                "style",
                "Indie Pastel",
                "Symmetrical cinematic shot inside a pastel-toned film set",
                Color::from_rgb(0.42, 0.56, 0.66),
            ),
            (
                "creator",
                "Zoom Out",
                "Slowly zooming-out drone shot pulling back from a figure in a vast sunset landscape",
                Color::from_rgb(0.76, 0.60, 0.42),
            ),
            (
                "creator",
                "Science Concept",
                "Educational video visualizing space and physics laws with holographic orbits",
                Color::from_rgb(0.24, 0.36, 0.48),
            ),
            (
                "gif",
                "Tiny World",
                "360-degree miniature planet timelapse wrapping a lush green forest",
                Color::from_rgb(0.32, 0.54, 0.44),
            ),
            (
                "style",
                "Misty Village",
                "Cinematic first-person walk through a misty historic village at dawn",
                Color::from_rgb(0.46, 0.44, 0.62),
            ),
            (
                "celebrate",
                "Latte Art",
                "Slow-motion close-up of warm latte art being poured on a cozy cafe table",
                Color::from_rgb(0.68, 0.48, 0.42),
            ),
        ];

        let visible_tpls: Vec<_> = templates
            .iter()
            .filter(|(cat, _, _, _)| self.video_category == "all" || self.video_category == *cat)
            .collect();

        let mut grid = column![].spacing(12).width(Fill);
        for chunk in visible_tpls.chunks(3) {
            let mut r = row![].spacing(12).width(Fill);
            for (_, name, prompt, tint) in chunk {
                let selected = self.video_selected_template.as_deref() == Some(*name);
                let bg = *tint;
                let card_visual = container(
                    column![
                        row![
                            space::horizontal(),
                            Icon::Video.view(18.0, Color::from_rgba(1.0, 1.0, 1.0, 0.72)),
                        ],
                        space::vertical(),
                        text(t(loc, name))
                            .size(14.5)
                            .font(font_semibold())
                            .color(Color::WHITE),
                    ]
                    .height(Fill),
                )
                .padding(16)
                .width(Fill)
                .height(Length::Fixed(132.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg)),
                    border: Border {
                        radius: 22.0.into(),
                        width: if selected { 2.5 } else { 0.0 },
                        color: accent,
                    },
                    ..container::Style::default()
                });

                r = r.push(
                    button(card_visual)
                        .on_press(Message::SelectVideoTemplate(
                            (*name).into(),
                            t(loc, prompt).into(),
                        ))
                        .padding(0)
                        .width(Fill)
                        .style(|_, _| button::Style::default()),
                );
            }
            for _ in chunk.len()..3 {
                r = r.push(space::horizontal().width(Fill));
            }
            grid = grid.push(r);
        }

        // 3. Bottom floating rounded composer card (selected template + input + `+` / `[Video]` / model / `↑` + 3-part pill)
        let mut comp_col = column![].spacing(10);

        if let Some(tpl_name) = &self.video_selected_template {
            comp_col = comp_col.push(
                container(
                    row![
                        Icon::Video.view(13.0, accent),
                        text(t(loc, tpl_name))
                            .size(12.5)
                            .font(font_medium())
                            .color(accent),
                        button(container(Icon::Close.view(11.0, accent)).center(Fill))
                            .on_press(Message::ClearVideoTemplate)
                            .padding(0)
                            .width(Length::Fixed(18.0))
                            .height(Length::Fixed(18.0))
                            .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 9.0)),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([4, 10])
                .style(move |_| container::Style {
                    background: Some(Background::Color(accent_soft)),
                    border: Border {
                        radius: 14.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }),
            );
        }

        let prompt_in = text_input(t(loc, "Describe your video scene"), &self.video_prompt_draft)
            .on_input(Message::VideoPromptChanged)
            .on_submit(Message::GenerateVideoPrompt)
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
            .unwrap_or_else(|| "Veo".into());
        let send_bg = mix(bg_composer, accent, if is_dark { 0.30 } else { 0.22 });
        let send_bg_hover = mix(bg_composer, accent, if is_dark { 0.42 } else { 0.34 });

        let mid_bar = row![
            button(container(Icon::Plus.view(18.0, text_primary)).center(Fill))
                .on_press(Message::OpenFilePicker)
                .padding(0)
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(32.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 16.0)),
            container(
                row![
                    Icon::Video.view(14.0, text_primary),
                    text(t(loc, "Video"))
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
            text(model_label)
                .size(12.5)
                .font(font_medium())
                .color(text_secondary),
            button(container(Icon::ArrowUp.view(16.0, text_strong)).center(Fill))
                .on_press(Message::GenerateVideoPrompt)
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

        let next_dur = match self.video_duration.as_str() {
            "5s" => "8s",
            "8s" => "10s",
            _ => "5s",
        };
        let next_aspect = if self.video_aspect == "16:9" {
            "9:16"
        } else {
            "16:9"
        };
        let aspect_text = if self.video_aspect == "16:9" {
            format!("{} (16:9)", t(loc, "Landscape"))
        } else {
            format!("{} (9:16)", t(loc, "Portrait"))
        };
        let style_text = self
            .video_selected_template
            .as_deref()
            .map(|s| t(loc, s))
            .unwrap_or_else(|| t(loc, "Style"));

        let opt_pill = |label: String, msg: Message| {
            button(
                row![
                    space::horizontal(),
                    text(label).size(12.5).font(font_medium()).color(text_primary),
                    Icon::ChevronDown.view(14.0, text_secondary),
                    space::horizontal(),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press(msg)
            .padding([8, 10])
            .width(Fill)
            .style(move |_, status| {
                let h = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if h {
                        bg_hover
                    } else {
                        Color::TRANSPARENT
                    })),
                    text_color: text_primary,
                    border: Border {
                        radius: 18.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    ..button::Style::default()
                }
            })
        };

        let next_format = if self.video_format == "gif" {
            "video"
        } else {
            "gif"
        };
        let format_label = if self.video_format == "gif" {
            t(loc, "Format: GIF")
        } else {
            t(loc, "Format: Video")
        };

        let bottom_pills = row![
            opt_pill(
                t(loc, &self.video_duration).to_string(),
                Message::SetVideoDuration(next_dur.into()),
            ),
            opt_pill(aspect_text, Message::SetVideoAspect(next_aspect.into())),
            opt_pill(
                format_label.to_string(),
                Message::SetVideoFormat(next_format.into()),
            ),
            opt_pill(
                style_text.to_string(),
                Message::SetVideoCategory(
                    if self.video_category == "style" {
                        "all"
                    } else {
                        "style"
                    }
                    .into()
                ),
            ),
        ]
        .spacing(8)
        .width(Fill);

        comp_col = comp_col.push(prompt_in).push(mid_bar).push(bottom_pills);

        let shadow_alpha = if is_dark { 0.34 } else { 0.08 };
        let floating_composer = container(comp_col)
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
                    offset: Vector::new(0.0, 6.0),
                    blur_radius: 22.0,
                },
                ..container::Style::default()
            });

        let top_scroll = self.wrap_section_page(
            column![cat_row, grid]
                .spacing(18)
                .align_x(Alignment::Center),
        );
        let dock = container(floating_composer)
            .padding(Padding {
                top: 6.0,
                right: 24.0,
                bottom: 16.0,
                left: 24.0,
            })
            .center_x(Fill)
            .width(Fill);

        column![top_scroll, dock].width(Fill).height(Fill).into()
    }

}
