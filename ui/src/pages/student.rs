#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    /// Student hub view (1:1 with official app): centered header + 4-column visual rounded cards + study notebooks + bottom composer.
    pub(crate) fn view_student(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;

        let header = column![
            Icon::School.view(28.0, text_primary),
            text(t(loc, "Level up your learning"))
                .size(28)
                .font(font_semibold())
                .color(text_strong),
        ]
        .spacing(10)
        .align_x(Alignment::Center);

        let cards: [(Icon, &'static str, Color, u16, i32, &'static str); 4] = [
            (
                Icon::Notebook,
                "Build a study notebook from a syllabus",
                Color::from_rgb(0.84, 0.90, 0.98),
                2,
                FEATURE_MODE_GUIDED_LEARNING,
                "Create a weekly study roadmap and key concept summary table based on my syllabus.",
            ),
            (
                Icon::Book,
                "Immersive exploration",
                Color::from_rgb(0.95, 0.88, 0.78),
                1,
                FEATURE_MODE_GUIDED_LEARNING,
                "Start a guided learning session exploring a new topic step by step with interactive questions.",
            ),
            (
                Icon::Check,
                "Practice quiz",
                Color::from_rgb(0.84, 0.94, 0.88),
                1,
                FEATURE_MODE_QUIZ,
                "Give me a 5-question practice quiz ordered by difficulty to check my understanding.",
            ),
            (
                Icon::Canvas,
                "Create flashcards",
                Color::from_rgb(0.92, 0.86, 0.97),
                1,
                FEATURE_MODE_FLASHCARDS,
                "Create a set of study flashcards with key terms and concise definitions.",
            ),
        ];

        let mut cards_row = row![].spacing(12).width(Fill);
        for (icon, title, tint, portion, fmode, prompt) in cards {
            let visual_bg = if pal.is_dark {
                mix(bg_composer, tint, 0.24)
            } else {
                tint
            };
            let visual_box = container(
                container(icon.view(28.0, accent))
                    .width(Length::Fixed(54.0))
                    .height(Length::Fixed(54.0))
                    .center(Length::Fixed(54.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(if pal.is_dark {
                            Color::from_rgba(1.0, 1.0, 1.0, 0.08)
                        } else {
                            Color::from_rgba(1.0, 1.0, 1.0, 0.72)
                        })),
                        border: Border {
                            radius: 16.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }),
            )
            .width(Fill)
            .height(Length::Fixed(116.0))
            .center(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(visual_bg)),
                border: Border {
                    radius: 16.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            });

            cards_row = cards_row.push(
                button(
                    column![
                        visual_box,
                        text(t(loc, title))
                            .size(13)
                            .font(font_medium())
                            .color(text_strong)
                            .wrapping(text::Wrapping::WordOrGlyph),
                    ]
                    .spacing(8)
                    .width(Fill),
                )
                .on_press(Message::StartFeaturePrompt(fmode, t(loc, prompt).into()))
                .padding(4)
                .width(Length::FillPortion(portion))
                .height(Length::Fixed(168.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 16.0)),
            );
        }
        let cards_section = container(cards_row).width(Fill);

        // Study notebooks section
        let mut nb_row = row![
            button(
                column![
                    Icon::Plus.view(18.0, accent),
                    text(t(loc, "New notebook"))
                        .size(13)
                        .font(font_medium())
                        .color(accent),
                ]
                .spacing(6)
                .align_x(Alignment::Center),
            )
            .on_press(Message::NewNotebook)
            .padding(16)
            .width(Length::Fixed(148.0))
            .height(Length::Fixed(88.0))
            .style(move |_, status| {
                let h = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if h { bg_hover } else { accent_soft })),
                    text_color: accent,
                    border: Border {
                        radius: 14.0.into(),
                        ..Border::default()
                    },
                    ..button::Style::default()
                }
            }),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        for nb in self.notebooks.iter().take(3) {
            let cnt = nb.source_count.max(nb.sources.len());
            let src_label = match loc {
                Locale::Ko => crate::i18n::ko_fmt1("sources_count", &cnt.to_string()),
                Locale::En => {
                    if cnt == 1 {
                        format!("{cnt} source")
                    } else {
                        format!("{cnt} sources")
                    }
                }
                Locale::Ja => format!("ソース {cnt}件"),
                Locale::Zh => format!("{cnt} 个来源"),
                Locale::Ru => format!("Источников: {cnt}"),
            };
            nb_row = nb_row.push(
                button(
                    column![
                        Icon::Notebook.view(16.0, text_secondary),
                        text(truncate_single_line(t(loc, &nb.title), 18))
                            .size(13)
                            .font(font_medium())
                            .color(text_strong),
                        text(src_label).size(11.5).color(text_secondary),
                    ]
                    .spacing(4),
                )
                .on_press(Message::OpenNotebook(nb.id.clone()))
                .padding(14)
                .width(Fill)
                .height(Length::Fixed(88.0))
                .style(move |_, status| {
                    let h = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if h { bg_hover } else { bg_composer })),
                        text_color: text_primary,
                        border: Border {
                            radius: 14.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..button::Style::default()
                    }
                }),
            );
        }

        let nb_section = column![
            row![
                text(t(loc, "Study notebooks"))
                    .size(14.5)
                    .font(font_semibold())
                    .color(text_strong),
                space::horizontal(),
                button(text(t(loc, "View all notebooks")).size(12.5).color(accent))
                    .on_press(Message::SwitchSection(ActiveSection::Notebooks))
                    .padding([4, 10])
                    .style(move |_, status| ghost_btn_style(status, accent_soft, accent, 10.0)),
            ]
            .align_y(Alignment::Center),
            nb_row,
        ]
        .spacing(10)
        .width(Fill);

        let top_scroll = self.wrap_section_page(
            column![
                space::vertical().height(Length::Fixed(10.0)),
                container(header).center_x(Fill).width(Fill),
                cards_section,
                nb_section,
            ]
            .spacing(22)
            .width(Fill),
        );

        let composer_dock = container(
            container(self.view_composer(false))
                .max_width(CONTENT_MAX_WIDTH)
                .width(Fill),
        )
        .padding(Padding {
            top: 8.0,
            right: 24.0,
            bottom: 16.0,
            left: 24.0,
        })
        .center_x(Fill)
        .width(Fill);

        column![top_scroll, composer_dock]
            .width(Fill)
            .height(Fill)
            .into()
    }

}
