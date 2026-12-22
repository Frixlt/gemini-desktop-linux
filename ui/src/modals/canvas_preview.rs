#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(crate) fn view_canvas_preview_modal<'a>(
        &'a self,
        preview: &'a CanvasPreviewState,
    ) -> Element<'a, Message> {
        let msg_idx = preview.msg_idx;
        let art_idx = preview.art_idx;
        let art = &preview.artifact;
        let is_md_doc = preview.parsed_markdown.is_some();
        let loc = self.locale;
        let pal = &self.palette;
        let bg_popover = pal.bg_popover;
        let bg_canvas = pal.bg_canvas;
        let bg_code = pal.bg_code;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;

        let backdrop = mouse_area(
            container(space::horizontal())
                .width(Fill)
                .height(Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.35))),
                    ..container::Style::default()
                }),
        )
        .on_press(Message::CloseCanvasPreview);

        let title_str = if art.title.trim().is_empty() {
            t(loc, "Canvas doc")
        } else {
            art.title.trim()
        };

        let mut header = row![
            Icon::Canvas.view(18.0, accent),
            text(title_str)
                .size(16)
                .font(font_semibold())
                .color(text_strong),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let badge_label = if !art.language.is_empty() {
            art.language.to_uppercase()
        } else if is_md_doc {
            "MARKDOWN".to_string()
        } else {
            String::new()
        };
        if !badge_label.is_empty() {
            header = header.push(
                container(
                    text(badge_label)
                        .size(11)
                        .font(font_medium())
                        .color(text_secondary),
                )
                .padding([2, 8])
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg_chip)),
                    border: Border {
                        radius: 8.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }),
            );
        }

        header = header.push(space::horizontal());

        header = header.push(
            button(text(t(loc, "Show in chat")).size(12).color(text_secondary))
                .on_press(Message::ShowCanvasInChat)
                .padding([5, 10])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
        );

        if is_md_doc {
            let toggle_label = if preview.show_raw {
                t(loc, "View document")
            } else {
                t(loc, "View source")
            };
            header = header.push(
                button(text(toggle_label).size(12).color(text_secondary))
                    .on_press(Message::ToggleCanvasRaw)
                    .padding([5, 10])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
            );
        }

        if !art.content.is_empty() {
            let copy_label = if is_md_doc {
                t(loc, "Copy content")
            } else {
                t(loc, "Copy code")
            };
            header = header.push(
                button(
                    row![
                        Icon::Copy.view(13.0, text_secondary),
                        text(copy_label).size(12).color(text_secondary),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::CopyCanvasPreview)
                .padding([5, 10])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
            );
        }

        if is_html_artifact(art) && !art.content.is_empty() {
            header = header.push(
                button(
                    row![
                        Icon::Play.view(13.0, accent),
                        text(t(loc, "Run in browser"))
                            .size(12)
                            .font(font_medium())
                            .color(accent),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::RunCanvasHtml(msg_idx, art_idx))
                .padding([5, 10])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if hovered {
                            bg_hover
                        } else {
                            accent_soft
                        })),
                        text_color: accent,
                        border: Border {
                            radius: 8.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }),
            );
        } else if !art.url.is_empty() {
            header = header.push(
                button(
                    row![
                        Icon::Share.view(13.0, accent),
                        text(t(loc, "Open in web"))
                            .size(12)
                            .font(font_medium())
                            .color(accent),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::OpenExternalUrl(art.url.clone()))
                .padding([5, 10])
                .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 8.0)),
            );
        }

        header = header.push(
            button(container(Icon::Close.view(15.0, text_secondary)).center(Fill))
                .on_press(Message::CloseCanvasPreview)
                .padding(0)
                .width(Length::Fixed(30.0))
                .height(Length::Fixed(30.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 15.0)),
        );

        let body: Element<'a, Message> = if let (false, Some(parsed)) =
            (preview.show_raw, preview.parsed_markdown.as_ref())
        {
            let rendered = markdown_view::view(
                parsed,
                self.palette.markdown_settings(),
                &self.palette,
                loc,
                markdown_view::RenderContext {
                    message_idx: msg_idx,
                    copy_target: markdown_view::CopyTarget::CanvasPreview,
                    generated_images: &[],
                    artifacts: &[],
                    artifact_metas: &[],
                    image_cache: &self.library_image_cache,
                    failed_images: &self.failed_image_keys,
                    inflight_images: &self.inflight_image_keys,
                    loading_phase: self.loading_phase,
                },
            );
            let scroll_fg = self.palette.text_primary;
            container(
                scrollable(container(rendered).padding([18, 22]).width(Fill))
                    .width(Fill)
                    .height(Fill)
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::default().width(6).scroller_width(6),
                    ))
                    .style(move |_, status| AppTheme::subtle_scrollable_style_with_fg(scroll_fg, status)),
            )
            .width(Fill)
            .height(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_canvas)),
                border: Border {
                    radius: 12.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..container::Style::default()
            })
            .into()
        } else {
            let text_code = self.palette.text_code;
            container(
                scrollable(
                    container(
                        text(&art.content)
                            .size(12.5)
                            .font(iced::Font::MONOSPACE)
                            .line_height(text::LineHeight::Relative(1.52))
                            .color(text_code),
                    )
                    .padding([14, 16]),
                )
                .width(Fill)
                .height(Fill)
                .direction(scrollable::Direction::Both {
                    vertical: scrollable::Scrollbar::default().width(6).scroller_width(6),
                    horizontal: scrollable::Scrollbar::default().width(6).scroller_width(6),
                })
                .style(move |_, status| AppTheme::subtle_scrollable_style_with_fg(text_code, status)),
            )
            .width(Fill)
            .height(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_code)),
                border: Border {
                    radius: 12.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..container::Style::default()
            })
            .into()
        };

        let canvas_modal_height = (self.window_height - 170.0).clamp(240.0, 640.0);
        let modal_card = container(column![header, body].spacing(12).width(Fill).height(Fill))
            .padding(18)
            .max_width(880.0)
            .width(Fill)
            .height(Length::Fixed(canvas_modal_height))
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_popover)),
                border: Border {
                    radius: 18.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.25),
                    offset: Vector::new(0.0, 12.0),
                    blur_radius: 32.0,
                },
                ..container::Style::default()
            });

        let centered = container(modal_card)
            .padding(24)
            .center_x(Fill)
            .center_y(Fill)
            .width(Fill)
            .height(Fill);

        stack![backdrop, centered].width(Fill).height(Fill).into()
    }

}
