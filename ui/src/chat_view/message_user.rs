#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_user_message<'a>(&'a self, idx: usize, msg: &'a ChatMessage) -> Element<'a, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_user = pal.bg_user_bubble;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;

                let mut col = column![].spacing(6).align_x(Alignment::End);

                if !msg.attachment_items.is_empty() {
                    let mut thumb_items: Vec<Element<'_, Message>> = Vec::new();
                    let mut chip_items: Vec<Element<'_, Message>> = Vec::new();
                    for att in &msg.attachment_items {
                        let key = markdown_view::turn_attachment_cache_key(&att.url);
                        if is_attachment_image(att)
                            && let Some(handle) = self.library_image_cache.get(&key)
                        {
                            let thumb_img = image(handle.clone())
                                .content_fit(ContentFit::Cover)
                                .width(Length::Fixed(88.0))
                                .height(Length::Fixed(88.0));
                            let thumb_card = container(thumb_img)
                                .clip(true)
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(bg_chip)),
                                    border: Border {
                                        radius: 12.0.into(),
                                        width: 1.0,
                                        color: border_subtle,
                                    },
                                    ..container::Style::default()
                                });
                            let preview_title = if !att.name.is_empty() {
                                att.name.clone()
                            } else {
                                t(loc, "Image preview").to_string()
                            };
                            thumb_items.push(
                                button(thumb_card)
                                    .on_press(Message::OpenImagePreview {
                                        cache_key: key.clone(),
                                        title: preview_title,
                                        source_url: att.url.clone(),
                                    })
                                    .padding(0)
                                    .style(move |_, status| {
                                        ghost_btn_style(status, bg_hover, text_primary, 12.0)
                                    })
                                    .into(),
                            );
                        } else {
                            let label = if !att.name.is_empty() {
                                att.name.as_str()
                            } else if is_attachment_image(att) {
                                t(loc, "Images")
                            } else {
                                t(loc, "Attachment")
                            };
                            let icon = if is_attachment_image(att) {
                                Icon::Image.view(12.0, text_secondary)
                            } else {
                                Icon::AttachFile.view(12.0, text_secondary)
                            };
                            let chip = container(
                                row![icon, text(label).size(12).color(text_secondary)]
                                    .spacing(5)
                                    .align_y(Alignment::Center),
                            )
                            .padding([4, 10])
                            .style(move |_| container::Style {
                                background: Some(Background::Color(bg_chip)),
                                border: Border {
                                    radius: 12.0.into(),
                                    width: 1.0,
                                    color: border_subtle,
                                },
                                ..container::Style::default()
                            });
                            if !att.url.is_empty() {
                                chip_items.push(
                                    button(chip)
                                        .on_press(Message::OpenExternalUrl(att.url.clone()))
                                        .padding(0)
                                        .style(move |_, status| {
                                            ghost_btn_style(status, bg_hover, text_secondary, 12.0)
                                        })
                                        .into(),
                                );
                            } else {
                                chip_items.push(chip.into());
                            }
                        }
                    }
                    if !thumb_items.is_empty() {
                        for chunk in chunk_elements(thumb_items, 3) {
                            col = col.push(row(chunk).spacing(8));
                        }
                    }
                    if !chip_items.is_empty() {
                        for chunk in chunk_elements(chip_items, 3) {
                            col = col.push(row(chunk).spacing(6));
                        }
                    }
                } else if !msg.attachments.is_empty() {
                    let chips: Vec<Element<'_, Message>> = msg
                        .attachments
                        .iter()
                        .map(|name| {
                            container(
                                row![
                                    Icon::AttachFile.view(12.0, text_secondary),
                                    text(name).size(12).color(text_secondary),
                                ]
                                .spacing(5)
                                .align_y(Alignment::Center),
                            )
                            .padding([4, 10])
                            .style(move |_| container::Style {
                                background: Some(Background::Color(bg_chip)),
                                border: Border {
                                    radius: 12.0.into(),
                                    width: 1.0,
                                    color: border_subtle,
                                },
                                ..container::Style::default()
                            })
                            .into()
                        })
                        .collect();
                    for chunk in chunk_elements(chips, 3) {
                        col = col.push(row(chunk).spacing(6));
                    }
                }

                if !msg.quoted_text.trim().is_empty() {
                    let quote_row = container(
                        row![
                            text("↳").size(13).color(text_muted),
                            crate::selectable_text::selectable_text(msg.quoted_text.trim())
                                .size(13)
                                .line_height(text::LineHeight::Relative(1.45))
                                .color(text_secondary)
                                .selection_color(pal.bg_active)
                                .wrapping(text::Wrapping::WordOrGlyph),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Start),
                    )
                    .padding([2, 4])
                    .max_width(540.0);
                    col = col.push(quote_row);
                }

                if !msg.raw_text.is_empty() {
                    let bubble = container(
                        crate::selectable_text::selectable_text(&msg.raw_text)
                            .size(15)
                            .line_height(text::LineHeight::Relative(1.58))
                            .color(text_primary)
                            .selection_color(pal.bg_active)
                            .wrapping(text::Wrapping::WordOrGlyph),
                    )
                    .padding([12, 20])
                    .max_width(580.0)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_user)),
                        border: Border {
                            radius: 22.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    });

                    col = col.push(bubble);
                    let copy_user_btn = button(
                        row![
                            Icon::Copy.view(12.5, text_muted),
                            text(t(loc, "Copy")).size(11.5).color(text_muted),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::CopyChatItem(idx))
                    .padding([3, 8])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_secondary, 8.0));
                    col = col.push(copy_user_btn);
                }
                row![space::horizontal(), col].width(Fill).into()
    }
}
