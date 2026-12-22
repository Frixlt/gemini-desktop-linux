#![allow(unused_imports)]
use super::*;
use std::collections::{HashMap, HashSet};

use crate::Message;
use crate::i18n::{Locale, t};
use crate::icons::Icon;
use crate::ipc::{GeneratedImage, TurnArtifact};
use crate::theme::{AppTheme, font_bold, font_medium, font_semibold};
use iced::alignment;
use iced::font::Weight;
use iced::widget::{
    button, checkbox, column, container, image, markdown, row, scrollable, space, text,
};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length, Padding, Pixels};


impl<'p> GeminiMarkdownViewer<'p> {

    pub(super) fn render_generated_image_slot<'a>(
        &self,
        img_idx: usize,
        ctx: &RenderContext<'a>,
    ) -> Element<'a, Message> {
        let loc = self.locale;
        let bg_card = self.palette.bg_composer;
        let bg_thought = self.palette.bg_thought;
        let bg_hover = self.palette.bg_hover;
        let border_col = self.palette.border;
        let text_primary = self.palette.text_primary;
        let text_secondary = self.palette.text_secondary;
        let accent = self.palette.accent;

        let matched = ctx.generated_images.get(img_idx);

        let Some(img_meta) = matched else {
            // Even without server media match, show an info chip instead of a fake googleusercontent URL.
            return container(
                row![
                    Icon::Image.view(16.0, text_secondary),
                    text(t(loc, "Generated image"))
                        .size(13)
                        .font(font_medium())
                        .color(text_primary),
                    space::horizontal(),
                    text(t(loc, "View in Gemini web"))
                        .size(12)
                        .color(text_secondary),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([10, 14])
            .max_width(420.0)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_thought)),
                border: Border {
                    radius: 12.0.into(),
                    width: 1.0,
                    color: border_col,
                },
                ..container::Style::default()
            })
            .into();
        };

        let cache_key = generated_image_cache_key(&img_meta.url);
        let title_str = if img_meta.title.trim().is_empty() {
            t(loc, "Generated image").to_string()
        } else {
            img_meta.title.clone()
        };

        let media_body: Element<'a, Message> = if let Some(handle) = ctx.image_cache.get(&cache_key)
        {
            button(
                container(
                    image(handle.clone())
                        .width(Length::Fill)
                        .height(Length::Fixed(340.0))
                        .content_fit(iced::ContentFit::Contain),
                )
                .padding(6)
                .width(Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg_thought)),
                    border: Border {
                        radius: iced::border::Radius {
                            top_left: 13.0,
                            top_right: 13.0,
                            bottom_right: 0.0,
                            bottom_left: 0.0,
                        },
                        ..Border::default()
                    },
                    ..container::Style::default()
                }),
            )
            .on_press(Message::OpenImagePreview {
                cache_key: cache_key.clone(),
                title: title_str.clone(),
                source_url: img_meta.url.clone(),
            })
            .padding(0)
            .width(Fill)
            .style(|_, _| button::Style {
                background: None,
                ..button::Style::default()
            })
            .into()
        } else if ctx.failed_images.contains(&cache_key) {
            let retry_key = cache_key.clone();
            container(
                column![
                    row![
                        Icon::Image.view(18.0, text_secondary),
                        text(t(loc, "Failed to load image"))
                            .size(13)
                            .color(text_secondary),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    button(text(t(loc, "Retry")).size(12).color(accent))
                        .on_press(Message::RetryLibraryImage(retry_key))
                        .padding([5, 12])
                        .style(move |_, status| {
                            let hovered = matches!(status, button::Status::Hovered);
                            button::Style {
                                background: Some(Background::Color(if hovered {
                                    bg_hover
                                } else {
                                    bg_card
                                })),
                                text_color: accent,
                                border: Border {
                                    radius: 8.0.into(),
                                    width: 1.0,
                                    color: border_col,
                                },
                                ..button::Style::default()
                            }
                        }),
                ]
                .spacing(10)
                .align_x(Alignment::Center),
            )
            .width(Fill)
            .height(Length::Fixed(150.0))
            .center(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_thought)),
                border: Border {
                    radius: iced::border::Radius {
                        top_left: 13.0,
                        top_right: 13.0,
                        bottom_right: 0.0,
                        bottom_left: 0.0,
                    },
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into()
        } else if ctx.inflight_images.contains(&cache_key) {
            crate::loading::markdown_image(
                self.palette,
                ctx.loading_phase,
                t(loc, "Loading image..."),
            )
        } else {
            let retry_key = cache_key.clone();
            let unloaded_msg = crate::i18n::t(loc, "Image not cached");
            container(
                column![
                    row![
                        Icon::Image.view(18.0, text_secondary),
                        text(unloaded_msg).size(13).color(text_secondary),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    button(text(t(loc, "Retry")).size(12).color(accent))
                        .on_press(Message::RetryLibraryImage(retry_key))
                        .padding([5, 12])
                        .style(move |_, status| {
                            let hovered = matches!(status, button::Status::Hovered);
                            button::Style {
                                background: Some(Background::Color(if hovered {
                                    bg_hover
                                } else {
                                    bg_card
                                })),
                                text_color: accent,
                                border: Border {
                                    radius: 8.0.into(),
                                    width: 1.0,
                                    color: border_col,
                                },
                                ..button::Style::default()
                            }
                        }),
                ]
                .spacing(10)
                .align_x(Alignment::Center),
            )
            .width(Fill)
            .height(Length::Fixed(150.0))
            .center(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_thought)),
                border: Border {
                    radius: iced::border::Radius {
                        top_left: 13.0,
                        top_right: 13.0,
                        bottom_right: 0.0,
                        bottom_left: 0.0,
                    },
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into()
        };

        let open_url = img_meta.url.clone();
        let footer = container(
            row![
                Icon::Image.view(14.0, accent),
                text(title_str)
                    .size(12.5)
                    .font(font_medium())
                    .color(text_primary),
                space::horizontal(),
                button(
                    row![
                        Icon::Video.view(12.5, text_secondary),
                        text(t(loc, "Animate")).size(12).color(text_secondary),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::AnimateGeneratedImage(ctx.message_idx, img_idx))
                .padding([4, 9])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: if hovered {
                            Some(Background::Color(bg_hover))
                        } else {
                            None
                        },
                        text_color: text_secondary,
                        border: Border {
                            radius: 8.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }),
                button(text(t(loc, "Open image")).size(12).color(accent))
                    .on_press(sanitize_link_click(open_url))
                    .padding([4, 10])
                    .style(move |_, status| {
                        let hovered = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: if hovered {
                                Some(Background::Color(bg_hover))
                            } else {
                                None
                            },
                            text_color: accent,
                            border: Border {
                                radius: 8.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }
                    }),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .padding([8, 12])
        .width(Fill);

        container(column![media_body, footer].width(Fill))
            .max_width(480.0)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_card)),
                border: Border {
                    radius: 14.0.into(),
                    width: 1.0,
                    color: border_col,
                },
                ..container::Style::default()
            })
            .into()
    }
}
