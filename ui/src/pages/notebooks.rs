#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    /// Notebooks view (1:1 with official app): shows only the clean 3-column large card grid by default; editor opens only on select/create.
    pub(crate) fn view_notebooks(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;

        let header = row![
            text(t(loc, "Notebooks"))
                .size(26)
                .font(font_semibold())
                .color(text_strong),
            space::horizontal(),
            button(
                row![
                    Icon::Plus.view(14.0, accent),
                    text(t(loc, "New notebook"))
                        .size(13)
                        .font(font_medium())
                        .color(accent),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(Message::NewNotebook)
            .padding([8, 16])
            .style(move |_, status| {
                let h = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if h { bg_hover } else { accent_soft })),
                    text_color: accent,
                    border: Border {
                        radius: 18.0.into(),
                        ..Border::default()
                    },
                    ..button::Style::default()
                }
            }),
        ]
        .align_y(Alignment::Center);

        // 3-column large card grid (1:1 with official app)
        let mut grid = column![].spacing(14);
        if self.notebooks.is_empty() && self.notebooks_loading {
            grid = grid.push(crate::loading::notebooks_grid(pal, self.loading_phase));
        } else if self.notebooks.is_empty() && !self.notebook_editor_open {
            grid = grid.push(
                container(
                    text(t(loc, "No notebooks yet."))
                        .size(13.5)
                        .color(text_secondary),
                )
                .padding(28)
                .width(Fill)
                .center_x(Fill)
                .style(move |_| card_style(bg_composer, border_subtle)),
            );
        } else {
            for chunk in self.notebooks.chunks(3) {
            let mut r = row![].spacing(14).width(Fill);
            for nb in chunk {
                let selected = self.notebook_editor_open
                    && !self.editing_notebook.id.is_empty()
                    && self.editing_notebook.id == nb.id;
                let cnt = nb.source_count.max(nb.sources.len());
                let meta_label = match loc {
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
                let badge = if nb.is_remote {
                    t(loc, "Cloud")
                } else {
                    t(loc, "Local")
                };
                r = r.push(
                    button(
                        column![
                            row![
                                container(if nb.emoji.trim().is_empty() {
                                    Element::from(Icon::Notebook.view(
                                        20.0,
                                        if selected { accent } else { text_secondary },
                                    ))
                                } else {
                                    text(nb.emoji.trim()).size(19.0).into()
                                })
                                .width(Length::Fixed(38.0))
                                .height(Length::Fixed(38.0))
                                .center(Length::Fixed(38.0))
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(if selected {
                                        accent_soft
                                    } else {
                                        bg_chip
                                    })),
                                    border: Border {
                                        radius: 12.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                                space::horizontal(),
                                container(text(badge).size(10.5).color(text_secondary))
                                    .padding([2, 8])
                                    .style(move |_| container::Style {
                                        background: Some(Background::Color(bg_chip)),
                                        border: Border {
                                            radius: 8.0.into(),
                                            ..Border::default()
                                        },
                                        ..container::Style::default()
                                    }),
                            ]
                            .align_y(Alignment::Center),
                            space::vertical(),
                            text(truncate_single_line(t(loc, &nb.title), 26))
                                .size(15)
                                .font(font_semibold())
                                .color(text_strong),
                            text(meta_label).size(12).color(text_secondary),
                        ]
                        .spacing(6)
                        .height(Fill),
                    )
                    .on_press(Message::OpenNotebook(nb.id.clone()))
                    .padding(18)
                    .width(Fill)
                    .height(Length::Fixed(146.0))
                    .style(move |_, status| {
                        let h = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if selected {
                                accent_soft
                            } else if h {
                                bg_hover
                            } else {
                                bg_composer
                            })),
                            text_color: text_primary,
                            border: Border {
                                radius: 18.0.into(),
                                width: if selected { 1.5 } else { 1.0 },
                                color: if selected { accent } else { border_subtle },
                            },
                            ..button::Style::default()
                        }
                    }),
                );
            }
                for _ in chunk.len()..3 {
                    r = r.push(space::horizontal().width(Fill));
                }
                grid = grid.push(r);
            }
        }

        let mut page = column![header].spacing(18);

        if self.notebook_editor_open {
            page = page.push(self.view_notebook_editor());
        }

        page = page.push(grid);
        self.wrap_section_page(page)
    }

}
