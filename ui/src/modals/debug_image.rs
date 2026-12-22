#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(crate) fn view_debug_info_modal(&self, idx: usize) -> Element<'_, Message> {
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

        let backdrop = mouse_area(
            container(space::horizontal())
                .width(Fill)
                .height(Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.30))),
                    ..container::Style::default()
                }),
        )
        .on_press(Message::CloseDebugInfo);

        let header = row![
            text(t(loc, "Debug information"))
                .size(16)
                .font(font_semibold())
                .color(text_strong),
            space::horizontal(),
            button(
                row![
                    Icon::Copy.view(13.0, accent),
                    text(t(loc, "Copy debug info"))
                        .size(12)
                        .font(font_medium())
                        .color(accent),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press(Message::CopyDebugInfo(idx))
            .padding([5, 10])
            .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 8.0)),
            button(container(Icon::Close.view(15.0, text_secondary)).center(Fill))
                .on_press(Message::CloseDebugInfo)
                .padding(0)
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(28.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 14.0)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let body: Element<'_, Message> = if let Some(msg) = self.messages.get(idx) {
            let conv_id = self.active_conv_id.as_deref().unwrap_or("-");
            let rows: Vec<(&str, String)> = vec![
                ("Conversation ID", conv_id.to_string()),
                (
                    "Request ID",
                    if msg.request_id.is_empty() {
                        "-".into()
                    } else {
                        msg.request_id.clone()
                    },
                ),
                (
                    "Response ID",
                    if msg.response_id.is_empty() {
                        "-".into()
                    } else {
                        msg.response_id.clone()
                    },
                ),
                (
                    "Model Display Name",
                    if msg.model_display_name.is_empty() {
                        "-".into()
                    } else {
                        msg.model_display_name.clone()
                    },
                ),
                (
                    "Model Attribution",
                    if msg.model_name.is_empty() {
                        "-".into()
                    } else {
                        msg.model_name.clone()
                    },
                ),
                ("Memory Saved", msg.memory_saved.to_string()),
                ("Tool Activities", msg.tool_activities.len().to_string()),
                ("Artifacts", msg.artifacts.len().to_string()),
                ("Segment Breaks", msg.segment_breaks.len().to_string()),
                ("Collapsed Browsers", msg.collapsed_browsers.len().to_string()),
                ("Body Chars", msg.raw_text.chars().count().to_string()),
            ];
            let mut list = column![].spacing(6);
            for (k, v) in rows {
                list = list.push(
                    container(
                        row![
                            text(k)
                                .size(12)
                                .font(font_medium())
                                .color(text_secondary)
                                .width(Length::Fixed(150.0)),
                            text(v).size(12).color(text_primary).width(Fill),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding([6, 10])
                    .width(Fill)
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
            list.into()
        } else {
            text(t(loc, "No debug information available."))
                .size(13)
                .color(text_muted)
                .into()
        };

        let card = container(column![header, body].spacing(12))
            .width(Length::Fixed(520.0))
            .padding(18)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_popover)),
                border: Border {
                    radius: 18.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.24),
                    offset: Vector::new(0.0, 10.0),
                    blur_radius: 30.0,
                },
                ..container::Style::default()
            });

        stack![backdrop, container(card).center(Fill)]
            .width(Fill)
            .height(Fill)
            .into()
    }

    /// macOS RobinService Terms of Service consent modal.
    pub(crate) fn view_image_preview_modal<'a>(
        &'a self,
        preview: &'a crate::ImagePreviewState,
    ) -> Element<'a, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_popover = pal.bg_popover;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;

        let backdrop = mouse_area(
            container(space::horizontal())
                .width(Fill)
                .height(Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.72))),
                    ..container::Style::default()
                }),
        )
        .on_press(Message::CloseImagePreview);

        let zoom_pct = (preview.zoom * 100.0).round() as i32;
        let mut header = row![
            text(truncate_single_line(&preview.title, 48))
                .size(14)
                .font(font_semibold())
                .color(text_strong),
            space::horizontal(),
            button(text("−").size(14).font(font_semibold()).color(text_primary))
                .on_press(Message::ImagePreviewZoomOut)
                .padding([4, 9])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
            button(text(format!("{zoom_pct}%")).size(12).color(text_secondary))
                .on_press(Message::ImagePreviewZoomReset)
                .padding([4, 8])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
            button(text("+").size(14).font(font_semibold()).color(text_primary))
                .on_press(Message::ImagePreviewZoomIn)
                .padding([4, 9])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
            button(
                row![
                    Icon::Copy.view(13.5, text_secondary),
                    text(t(loc, "Copy")).size(12).color(text_secondary),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press(Message::CopyPreviewImage)
            .padding([5, 10])
            .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 9.0)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let is_web_url = preview.source_url.starts_with("http://")
            || preview.source_url.starts_with("https://");
        let local_path_opt: Option<std::path::PathBuf> = preview
            .source_url
            .strip_prefix("local://")
            .map(std::path::PathBuf::from)
            .or_else(|| crate::filepicker::file_uri_to_path(&preview.source_url));
        let existing_local_path = local_path_opt.as_ref().filter(|p| p.exists()).cloned();
        if is_web_url {
            header = header.push(
                button(
                    row![
                        Icon::Share.view(13.5, text_secondary),
                        text(t(loc, "Open in browser"))
                            .size(12)
                            .color(text_secondary),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::OpenExternalUrl(preview.source_url.clone()))
                .padding([5, 10])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 9.0)),
            );
        } else if let Some(local_path) = existing_local_path {
            header = header
                .push(
                    button(
                        row![
                            Icon::Share.view(13.5, text_secondary),
                            text(t(loc, "Open file")).size(12).color(text_secondary),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::OpenLocalFile(local_path.clone()))
                    .padding([5, 10])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 9.0)),
                )
                .push(
                    button(
                        row![
                            Icon::FolderOpen.view(13.5, text_secondary),
                            text(t(loc, "Show in folder")).size(12).color(text_secondary),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::ShowInFolder(local_path.clone()))
                    .padding([5, 10])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 9.0)),
                )
                .push(
                    button(
                        row![
                            Icon::Copy.view(13.5, text_secondary),
                            text(t(loc, "Copy path")).size(12).color(text_secondary),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::CopyLocalPath(local_path))
                    .padding([5, 10])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 9.0)),
                );
        }

        header = header.push(
            button(container(Icon::Close.view(16.0, text_secondary)).center(Fill))
                .on_press(Message::CloseImagePreview)
                .padding(0)
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(32.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 16.0)),
        );

        let img_w = (self.window_width - 120.0).clamp(320.0, 1280.0);
        let img_h = (self.window_height - 170.0).clamp(240.0, 860.0);
        let zoom = preview.zoom.clamp(0.5, 4.0);
        let zoomed_w = img_w * zoom;
        let zoomed_h = img_h * zoom;

        let handle_opt = self
            .library_image_cache
            .get(&preview.cache_key)
            .or_else(|| {
                local_path_opt
                    .as_ref()
                    .and_then(|p| self.attached_image_thumbs.get(p))
            });

        let body: Element<'a, Message> = if let Some(handle) = handle_opt {
            let img_el = image(handle.clone())
                .content_fit(ContentFit::Contain)
                .width(Length::Fixed(zoomed_w))
                .height(Length::Fixed(zoomed_h));
            if (zoom - 1.0).abs() > 0.01 {
                scrollable(container(img_el).center_x(Length::Fixed(zoomed_w.max(img_w))))
                    .width(Length::Fixed(img_w))
                    .height(Length::Fixed(img_h))
                    .direction(scrollable::Direction::Both {
                        vertical: scrollable::Scrollbar::default().width(6).scroller_width(6),
                        horizontal: scrollable::Scrollbar::default().width(6).scroller_width(6),
                    })
                    .into()
            } else {
                container(img_el)
                    .width(Length::Fixed(img_w))
                    .height(Length::Fixed(img_h))
                    .center(Fill)
                    .into()
            }
        } else {
            container(
                text(t(loc, "Failed to load image"))
                    .size(13)
                    .color(text_secondary),
            )
            .width(Length::Fixed(img_w.min(480.0)))
            .height(Length::Fixed(220.0))
            .center(Fill)
            .into()
        };

        let card = container(column![header, body].spacing(12))
            .padding(16)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_popover)),
                border: Border {
                    radius: 16.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.40),
                    offset: Vector::new(0.0, 12.0),
                    blur_radius: 40.0,
                },
                ..container::Style::default()
            });

        stack![backdrop, container(card).center(Fill)]
            .width(Fill)
            .height(Fill)
            .into()
    }
}
