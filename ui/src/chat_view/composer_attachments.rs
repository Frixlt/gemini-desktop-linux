#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn push_composer_attachments_and_quote<'a>(
        &'a self,
        mut card_col: iced::widget::Column<'a, Message>,
    ) -> iced::widget::Column<'a, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;

        // Compact quoted-reply bar when replying to a selected snippet ("↳ Ask Gemini").
        if let Some(ref quote) = self.reply_quote {
            let preview = truncate_single_line(quote, 96);
            let quote_bar = container(
                row![
                    text("↳").size(13.0).color(accent),
                    text(preview)
                        .size(12.5)
                        .color(text_secondary)
                        .width(Fill),
                    button(container(Icon::Close.view(12.0, text_secondary)).center(Fill))
                        .on_press(Message::ClearReplyQuote)
                        .padding(0)
                        .width(Length::Fixed(20.0))
                        .height(Length::Fixed(20.0))
                        .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 10.0)),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .padding([6, 10])
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_chip)),
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..container::Style::default()
            });
            card_col = card_col.push(quote_bar);
        }

        // Show preview chips for attachments and screenshots.
        if !self.attached_files.is_empty() {
            let mut screenshot_idx = 0usize;
            let mut thumb_cards: Vec<Element<'_, Message>> = Vec::new();
            let mut file_chips: Vec<Element<'_, Message>> = Vec::new();

            for (i, p) in self.attached_files.iter().enumerate() {
                let is_shot = crate::capture::is_screenshot_file(p);
                let display_name = if is_shot {
                    screenshot_idx += 1;
                    format!("{} {screenshot_idx}", t(loc, "Screenshot"))
                } else {
                    p.file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| p.display().to_string())
                };
                let size_label = self
                    .attached_file_sizes
                    .get(p)
                    .copied()
                    .map(format_compact_bytes)
                    .unwrap_or_default();

                if let Some(handle) = self.attached_image_thumbs.get(p) {
                    let local_url = format!("local://{}", p.display());
                    let cache_key = crate::markdown_view::turn_attachment_cache_key(&local_url);
                    let thumb_img = image(handle.clone())
                        .width(Length::Fixed(54.0))
                        .height(Length::Fixed(54.0))
                        .content_fit(ContentFit::Cover);
                    let sub_label = if size_label.is_empty() {
                        if is_shot {
                            t(loc, "Screenshot").to_string()
                        } else {
                            t(loc, "Images").to_string()
                        }
                    } else {
                        format!(
                            "{} · {}",
                            if is_shot {
                                t(loc, "Screenshot")
                            } else {
                                t(loc, "Images")
                            },
                            size_label
                        )
                    };
                    let preview_btn = button(
                        row![
                            container(thumb_img)
                                .clip(true)
                                .style(move |_| container::Style {
                                    border: Border {
                                        radius: 8.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                            column![
                                text(truncate_filename_preserve_ext(&display_name, 18))
                                    .size(12)
                                    .font(font_medium())
                                    .color(text_primary),
                                text(sub_label)
                                    .size(10.5)
                                    .color(text_muted),
                            ]
                            .spacing(2),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::OpenImagePreview {
                        cache_key,
                        title: display_name.clone(),
                        source_url: local_url,
                    })
                    .padding(0)
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0));
                    let card = container(
                        row![
                            preview_btn,
                            button(container(Icon::Close.view(12.0, text_secondary)).center(Fill))
                                .on_press(Message::RemoveAttachment(i))
                                .padding(0)
                                .width(Length::Fixed(20.0))
                                .height(Length::Fixed(20.0))
                                .style(move |_, status| {
                                    ghost_btn_style(status, bg_hover, text_secondary, 10.0)
                                }),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding(Padding {
                        top: 4.0,
                        right: 6.0,
                        bottom: 4.0,
                        left: 4.0,
                    })
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_chip)),
                        border: Border {
                            radius: 12.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    });
                    thumb_cards.push(card.into());
                } else {
                    let chip_text = if size_label.is_empty() {
                        truncate_filename_preserve_ext(&display_name, 24)
                    } else {
                        format!(
                            "{} ({})",
                            truncate_filename_preserve_ext(&display_name, 20),
                            size_label
                        )
                    };
                    let chip = container(
                        row![
                            if is_shot {
                                Icon::ScreenShare.view(12.5, text_secondary)
                            } else {
                                Icon::AttachFile.view(12.5, text_secondary)
                            },
                            text(chip_text).size(12).color(text_primary),
                            button(container(Icon::Close.view(11.5, text_secondary)).center(Fill))
                                .on_press(Message::RemoveAttachment(i))
                                .padding(0)
                                .width(Length::Fixed(18.0))
                                .height(Length::Fixed(18.0))
                                .style(move |_, status| {
                                    ghost_btn_style(status, bg_hover, text_secondary, 9.0)
                                }),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    )
                    .padding([4, 9])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_chip)),
                        border: Border {
                            radius: 12.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    });
                    file_chips.push(chip.into());
                }
            }

            let mut chip_rows = column![].spacing(6);
            if !thumb_cards.is_empty() {
                for chunk in chunk_elements(thumb_cards, 3) {
                    chip_rows = chip_rows.push(row(chunk).spacing(8).align_y(Alignment::Center));
                }
            }
            if !file_chips.is_empty() {
                for chunk in chunk_elements(file_chips, 3) {
                    chip_rows = chip_rows.push(row(chunk).spacing(6).align_y(Alignment::Center));
                }
            }
            card_col = card_col.push(chip_rows);
        }
        card_col
    }
}
