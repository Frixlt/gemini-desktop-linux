#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_notebook_editor(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let accent_fg = pal.accent_fg;
        let danger = pal.danger;
            let title_in = text_input(t(loc, "Notebook title"), &self.editing_notebook.title)
                .on_input(Message::NotebookTitleChanged)
                .size(14.5)
                .padding([9, 12])
                .style(move |_, _| text_input::Style {
                    background: Background::Color(bg_chip),
                    border: Border {
                        radius: 12.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    icon: text_muted,
                    placeholder: text_muted,
                    value: text_primary,
                    selection: accent_soft,
                });
            let desc_in = text_input(t(loc, "Description (optional)"), &self.editing_notebook.description)
                .on_input(Message::NotebookDescChanged)
                .size(13)
                .padding([8, 12])
                .style(move |_, _| text_input::Style {
                    background: Background::Color(bg_chip),
                    border: Border {
                        radius: 12.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    icon: text_muted,
                    placeholder: text_muted,
                    value: text_primary,
                    selection: accent_soft,
                });

            let sources_header = match loc {
                Locale::Ko => crate::i18n::ko_fmt2(
                    "notebook_sources",
                    &self.editing_notebook.source_count.to_string(),
                    &self.editing_notebook.sources.len().to_string(),
                ),
                Locale::En => format!(
                    "Source files ({} cloud / {} local)",
                    self.editing_notebook.source_count,
                    self.editing_notebook.sources.len()
                ),
                Locale::Ja => format!(
                    "ソースファイル (クラウド {}件 / ローカル {}件)",
                    self.editing_notebook.source_count,
                    self.editing_notebook.sources.len()
                ),
                Locale::Zh => format!(
                    "源文件（云端 {} 个 / 本地 {} 个）",
                    self.editing_notebook.source_count,
                    self.editing_notebook.sources.len()
                ),
                Locale::Ru => format!(
                    "Исходные файлы (облако: {} / локально: {})",
                    self.editing_notebook.source_count,
                    self.editing_notebook.sources.len()
                ),
            };
            let mut sources_col = column![
                row![
                    text(sources_header)
                        .size(12.5)
                        .font(font_medium())
                        .color(text_secondary),
                    space::horizontal(),
                    button(
                        row![
                            Icon::Plus.view(13.0, accent),
                            text(t(loc, "Add local source")).size(12).color(accent),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::AddNotebookSource)
                    .padding([4, 10])
                    .style(move |_, status| ghost_btn_style(status, accent_soft, accent, 10.0)),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(6);

            let mut emoji_row = row![
                text(t(loc, "Choose icon"))
                    .size(12)
                    .font(font_medium())
                    .color(text_secondary),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            for em in ["", "📓", "📚", "💡", "🔬", "💻", "🎨", "🧭", "📌"] {
                let is_cur = self.editing_notebook.emoji.trim() == em;
                let label = if em.is_empty() { "·" } else { em };
                emoji_row = emoji_row.push(
                    button(text(label).size(14))
                        .on_press(Message::NotebookEmojiChanged(em.to_string()))
                        .padding([3, 7])
                        .style(move |_, status| {
                            let h = matches!(status, button::Status::Hovered);
                            button::Style {
                                background: Some(Background::Color(if is_cur {
                                    accent_soft
                                } else if h {
                                    bg_hover
                                } else {
                                    bg_chip
                                })),
                                text_color: text_primary,
                                border: Border {
                                    radius: 8.0.into(),
                                    width: 1.0,
                                    color: if is_cur { accent } else { border_subtle },
                                },
                                ..button::Style::default()
                            }
                        }),
                );
            }

            let url_source_row = row![
                text_input(
                    t(loc, "Paste website or YouTube URL…"),
                    &self.notebook_url_draft,
                )
                .on_input(Message::NotebookUrlDraftChanged)
                .on_submit(Message::AddNotebookUrlSource)
                .size(12.5)
                .padding([7, 10])
                .width(Fill)
                .style(move |_, _| text_input::Style {
                    background: Background::Color(bg_chip),
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    icon: text_muted,
                    placeholder: text_muted,
                    value: text_primary,
                    selection: accent_soft,
                }),
                button(text(t(loc, "Add URL")).size(12).font(font_medium()).color(accent))
                    .on_press(Message::AddNotebookUrlSource)
                    .padding([7, 12])
                    .style(move |_, status| ghost_btn_style(status, accent_soft, accent, 10.0)),
            ]
            .spacing(8)
            .align_y(Alignment::Center);

            let text_source_row = row![
                text_input(
                    t(loc, "Paste copied text source…"),
                    &self.notebook_text_draft,
                )
                .on_input(Message::NotebookTextDraftChanged)
                .on_submit(Message::AddNotebookTextSource)
                .size(12.5)
                .padding([7, 10])
                .width(Fill)
                .style(move |_, _| text_input::Style {
                    background: Background::Color(bg_chip),
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    icon: text_muted,
                    placeholder: text_muted,
                    value: text_primary,
                    selection: accent_soft,
                }),
                button(text(t(loc, "Add text")).size(12).font(font_medium()).color(accent))
                    .on_press(Message::AddNotebookTextSource)
                    .padding([7, 12])
                    .style(move |_, status| ghost_btn_style(status, accent_soft, accent, 10.0)),
            ]
            .spacing(8)
            .align_y(Alignment::Center);

            sources_col = sources_col.push(emoji_row).push(url_source_row).push(text_source_row);

            for (i, src) in self.editing_notebook.sources.iter().enumerate() {
                sources_col = sources_col.push(
                    row![
                        Icon::AttachFile.view(13.0, text_secondary),
                        text(truncate_single_line(src, 60))
                            .size(12.5)
                            .color(text_primary)
                            .width(Fill),
                        button(container(Icon::Close.view(12.0, text_secondary)).center(Fill))
                            .on_press(Message::RemoveNotebookSource(i))
                            .padding(0)
                            .width(Length::Fixed(22.0))
                            .height(Length::Fixed(22.0))
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, text_secondary, 8.0)
                            }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            }

            let notes_ed = text_editor(&self.notebook_notes_editor)
                .placeholder(t(loc, "Write notes or reference context for this notebook..."))
                .on_action(Message::NotebookNotesAction)
                .height(Length::Fixed(104.0))
                .size(13.5)
                .padding(10)
                .style(move |_, _| text_editor::Style {
                    background: Background::Color(bg_chip),
                    border: Border {
                        radius: 12.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    placeholder: text_muted,
                    value: text_primary,
                    selection: accent_soft,
                });

            let mut footer_btns = row![
                button(
                    text(t(loc, "Save"))
                        .size(13)
                        .font(font_medium())
                        .color(accent_fg),
                )
                .on_press(Message::SaveNotebook)
                .padding([8, 16])
                .style(move |_, _| button::Style {
                    background: Some(Background::Color(accent)),
                    text_color: accent_fg,
                    border: Border {
                        radius: 12.0.into(),
                        ..Border::default()
                    },
                    ..button::Style::default()
                }),
                button(
                    row![
                        Icon::Sparkle.view(14.0, accent),
                        text(t(loc, "Chat with notebook"))
                            .size(13)
                            .font(font_medium())
                            .color(accent),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::ChatWithNotebook)
                .padding([8, 14])
                .style(move |_, status| {
                    let h = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if h { bg_hover } else { accent_soft })),
                        text_color: accent,
                        border: Border {
                            radius: 12.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }),
                space::horizontal(),
            ]
            .spacing(8)
            .align_y(Alignment::Center);

            if !self.editing_notebook.id.is_empty() && !self.editing_notebook.is_remote {
                footer_btns = footer_btns.push(
                    button(text(t(loc, "Delete")).size(12.5).color(danger))
                        .on_press(Message::DeleteNotebook(self.editing_notebook.id.clone()))
                        .padding([7, 12])
                        .style(move |_, status| ghost_btn_style(status, bg_hover, danger, 10.0)),
                );
            }

            let editor_card = container(
                column![
                    row![
                        text(t(loc, "Notebook details / edit"))
                            .size(14.5)
                            .font(font_semibold())
                            .color(text_strong),
                        space::horizontal(),
                        button(container(Icon::Close.view(15.0, text_secondary)).center(Fill))
                            .on_press(Message::CloseNotebookEditor)
                            .padding(0)
                            .width(Length::Fixed(28.0))
                            .height(Length::Fixed(28.0))
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, text_primary, 14.0)
                            }),
                    ]
                    .align_y(Alignment::Center),
                    title_in,
                    desc_in,
                    sources_col,
                    notes_ed,
                    footer_btns,
                ]
                .spacing(12),
            )
            .padding(16)
            .width(Fill)
            .style(move |_| card_style(bg_composer, border_subtle));

            editor_card.into()

    }
}
