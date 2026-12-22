#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(crate) fn view_library(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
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

        let filter_pill = |code: &'static str, label: &'static str| {
            let active = self.library_filter == code;
            button(
                text(label)
                    .size(12.5)
                    .font(if active { font_medium() } else { font_regular() })
                    .color(if active { accent } else { text_primary }),
            )
            .on_press(Message::SetLibraryFilter(code.into()))
            .padding([5, 13])
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if active {
                        accent_soft
                    } else if hovered {
                        bg_hover
                    } else {
                        bg_chip
                    })),
                    text_color: if active { accent } else { text_primary },
                    border: Border {
                        radius: 16.0.into(),
                        ..Border::default()
                    },
                    ..button::Style::default()
                }
            })
        };

        let header = row![
            text(t(loc, "Library"))
                .size(26)
                .font(font_semibold())
                .color(text_strong),
            space::horizontal(),
            filter_pill("all", t(loc, "All")),
            filter_pill("document", t(loc, "Documents")),
            filter_pill("image", t(loc, "Media")),
            filter_pill("file", t(loc, "Local files")),
            button(container(Icon::Refresh.view(15.0, text_secondary)).center(Fill))
                .on_press(Message::SwitchSection(ActiveSection::Library))
                .padding(0)
                .width(Length::Fixed(30.0))
                .height(Length::Fixed(30.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 15.0)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let docs: Vec<_> = self
            .library_items
            .iter()
            .filter(|it| it.kind == "document")
            .collect();
        let media: Vec<_> = self
            .library_items
            .iter()
            .filter(|it| it.kind == "image" || it.kind == "video" || it.kind == "audio")
            .collect();
        let local_files: Vec<_> = self
            .library_items
            .iter()
            .filter(|it| !it.is_remote)
            .collect();

        let mut body = column![header].spacing(20);

        let show_docs = matches!(self.library_filter.as_str(), "all" | "document");
        let show_media = matches!(self.library_filter.as_str(), "all" | "image");
        let show_files = self.library_filter == "file";

        if self.library_items.is_empty() {
            if self.library_loading {
                body = body.push(crate::loading::library(pal, self.loading_phase));
                return self.wrap_section_page(body);
            }
            body = body.push(
                container(
                    column![
                        Icon::Library.view(28.0, text_muted),
                        text(t(loc, "No library items to display"))
                            .size(15)
                            .font(font_medium())
                            .color(text_primary),
                        text(t(
                            loc,
                            "Canvas documents, generated images, and attached files will appear here.",
                        ))
                        .size(13)
                        .color(text_secondary),
                    ]
                    .spacing(8)
                    .align_x(Alignment::Center),
                )
                .padding(40)
                .width(Fill)
                .center_x(Fill)
                .style(move |_| card_style(bg_composer, border_subtle)),
            );
            return self.wrap_section_page(body);
        }

        // 1. Documents section (1:1 with official app — single-line rounded gray cards)
        if show_docs && !docs.is_empty() {
            let doc_limit = if self.library_filter == "all" { 4 } else { docs.len() };
            let mut doc_hdr = row![
                text(t(loc, "Documents"))
                    .size(15.5)
                    .font(font_semibold())
                    .color(text_strong),
                space::horizontal(),
            ]
            .align_y(Alignment::Center);
            if self.library_filter == "all" && docs.len() > 3 {
                doc_hdr = doc_hdr.push(
                    button(container(Icon::ChevronRight.view(15.0, text_primary)).center(Fill))
                        .on_press(Message::SetLibraryFilter("document".into()))
                        .padding(0)
                        .width(Length::Fixed(30.0))
                        .height(Length::Fixed(30.0))
                        .style(move |_, status| {
                            let h = matches!(status, button::Status::Hovered);
                            button::Style {
                                background: Some(Background::Color(if h { bg_hover } else { bg_chip })),
                                text_color: text_primary,
                                border: Border {
                                    radius: 15.0.into(),
                                    ..Border::default()
                                },
                                ..button::Style::default()
                            }
                        }),
                );
            }
            let mut doc_col = column![doc_hdr].spacing(8);
            for it in docs.iter().take(doc_limit) {
                let display_title = t(loc, &it.title);
                let sub = if !it.preview.is_empty() {
                    truncate_single_line(&it.preview, 72)
                } else if !it.content_preview.is_empty() {
                    truncate_single_line(&it.content_preview, 72)
                } else {
                    t(loc, "Canvas doc").to_string()
                };
                let row_el = row![
                    Icon::Canvas.view(17.0, text_secondary),
                    column![
                        text(truncate_single_line(display_title, 56))
                            .size(14)
                            .font(font_medium())
                            .color(text_strong),
                        text(sub).size(12).color(text_secondary),
                    ]
                    .spacing(2)
                    .width(Fill),
                ]
                .spacing(12)
                .align_y(Alignment::Center);

                let btn = button(row_el)
                    .on_press_maybe((!it.conversation_id.is_empty()).then(|| {
                        Message::SelectConversation(it.conversation_id.clone(), it.title.clone())
                    }))
                    .padding([13, 16])
                    .width(Fill)
                    .style(move |_, status| {
                        let h = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if h { bg_hover } else { bg_chip })),
                            text_color: text_primary,
                            border: Border {
                                radius: 14.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }
                    });
                doc_col = doc_col.push(btn);
            }
            body = body.push(doc_col);
        }

        // 2. Media section (1:1 with official app — 4-column square rounded thumbnail grid)
        if show_media && !media.is_empty() {
            let mut media_col = column![
                text(t(loc, "Media"))
                    .size(15.5)
                    .font(font_semibold())
                    .color(text_strong),
            ]
            .spacing(10);

            for (chunk_idx, chunk) in media.chunks(4).enumerate() {
                let mut r = row![].spacing(6).width(Fill);
                for (item_idx, it) in chunk.iter().enumerate() {
                    let tile_stagger = ((chunk_idx * 4 + item_idx) % 8) as f32 * 0.04;
                    let thumb: Element<'_, Message> = if let Some(h) =
                        self.library_image_cache.get(&it.id)
                    {
                        image(h.clone())
                            .width(Fill)
                            .height(Length::Fixed(164.0))
                            .content_fit(ContentFit::Cover)
                            .into()
                    } else if self.failed_image_keys.contains(&it.id) {
                        container(
                            column![
                                Icon::Image.view(20.0, text_muted),
                                button(text(t(loc, "Retry")).size(11).color(accent))
                                    .on_press(Message::RetryImageLoad(
                                        it.id.clone(),
                                        it.url.clone(),
                                    ))
                                    .padding([3, 8])
                                    .style(move |_, status| {
                                        ghost_btn_style(status, bg_hover, accent, 8.0)
                                    }),
                            ]
                            .spacing(6)
                            .align_x(Alignment::Center),
                        )
                        .width(Fill)
                        .height(Length::Fixed(164.0))
                        .center(Fill)
                        .into()
                    } else if self.inflight_image_keys.contains(&it.id) {
                        crate::loading::image_tile(pal, self.loading_phase, tile_stagger, 164.0, 0.0)
                    } else {
                        container(
                            column![
                                if it.kind == "video" {
                                    Icon::Video.view(22.0, text_muted)
                                } else {
                                    Icon::Image.view(22.0, text_muted)
                                },
                                text(truncate_single_line(t(loc, &it.title), 14))
                                    .size(11)
                                    .color(text_muted),
                            ]
                            .spacing(6)
                            .align_x(Alignment::Center),
                        )
                        .width(Fill)
                        .height(Length::Fixed(164.0))
                        .center(Fill)
                        .into()
                    };

                    let tile_inner: Element<'_, Message> = if it.kind == "video" {
                        let badge = container(
                            container(Icon::Video.view(13.0, Color::WHITE))
                                .padding(6)
                                .style(|_| container::Style {
                                    background: Some(Background::Color(Color::from_rgba(
                                        0.0, 0.0, 0.0, 0.55,
                                    ))),
                                    border: Border {
                                        radius: 14.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                        )
                        .width(Fill)
                        .height(Fill)
                        .align_x(Alignment::Start)
                        .align_y(Alignment::End)
                        .padding(8);
                        stack![thumb, badge].width(Fill).height(Length::Fixed(164.0)).into()
                    } else {
                        thumb
                    };

                    let tile = container(tile_inner)
                        .clip(true)
                        .width(Fill)
                        .height(Length::Fixed(164.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(bg_thought)),
                            border: Border {
                                radius: 12.0.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        });

                    let tile_btn = button(tile)
                        .on_press_maybe((!it.conversation_id.is_empty()).then(|| {
                            Message::SelectConversation(
                                it.conversation_id.clone(),
                                it.title.clone(),
                            )
                        }))
                        .padding(0)
                        .width(Fill)
                        .style(|_, _| button::Style::default());
                    r = r.push(tile_btn);
                }
                for _ in chunk.len()..4 {
                    r = r.push(space::horizontal().width(Fill));
                }
                media_col = media_col.push(r);
            }
            body = body.push(media_col);
        }

        // 3. Local files filter view
        if show_files {
            if local_files.is_empty() {
                body = body.push(
                    container(
                        text(t(loc, "No library items to display"))
                            .size(13.5)
                            .color(text_secondary),
                    )
                    .padding(28)
                    .width(Fill)
                    .center_x(Fill)
                    .style(move |_| card_style(bg_composer, border_subtle)),
                );
            } else {
                let mut f_col = column![].spacing(8);
                for it in local_files {
                    f_col = f_col.push(
                        container(
                            row![
                                Icon::AttachFile.view(16.0, text_secondary),
                                text(truncate_single_line(t(loc, &it.title), 44))
                                    .size(13.5)
                                    .font(font_medium())
                                    .color(text_strong)
                                    .width(Fill),
                                button(text(t(loc, "Attach to chat")).size(12).color(accent))
                                    .on_press(Message::AttachLibraryPath(it.path.clone()))
                                    .padding([5, 11])
                                    .style(move |_, status| {
                                        ghost_btn_style(status, accent_soft, accent, 10.0)
                                    }),
                            ]
                            .spacing(10)
                            .align_y(Alignment::Center),
                        )
                        .padding([11, 14])
                        .width(Fill)
                        .style(move |_| card_style(bg_composer, border_subtle)),
                    );
                }
                body = body.push(f_col);
            }
        }

        self.wrap_section_page(body)
    }

}
