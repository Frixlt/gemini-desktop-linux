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

    pub(super) fn render_local_image_slot<'a>(
        &self,
        img_ref: &LocalImageRef,
        ctx: &RenderContext<'a>,
    ) -> Element<'a, Message> {
        let loc = self.locale;
        let bg_card = self.palette.bg_composer;
        let bg_thought = self.palette.bg_thought;
        let bg_hover = self.palette.bg_hover;
        let accent = self.palette.accent;
        let border_col = self.palette.border;
        let text_primary = self.palette.text_primary;
        let text_secondary = self.palette.text_secondary;

        let cache_key = local_image_cache_key(&img_ref.path);
        let title_str = if img_ref.alt.trim().is_empty() {
            img_ref
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_else(|| t(loc, "Local image"))
                .to_string()
        } else {
            img_ref.alt.clone()
        };

        let media_body: Element<'a, Message> = if let Some(handle) = ctx.image_cache.get(&cache_key)
        {
            let preview_msg = Message::OpenImagePreview {
                cache_key: cache_key.clone(),
                title: title_str.clone(),
                source_url: img_ref.uri.clone(),
            };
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
            .on_press(preview_msg)
            .padding(0)
            .width(Fill)
            .style(move |_, _| button::Style {
                background: None,
                ..button::Style::default()
            })
            .into()
        } else if ctx.failed_images.contains(&cache_key) {
            container(
                row![
                    Icon::Image.view(18.0, text_secondary),
                    text(t(loc, "Failed to load image"))
                        .size(13)
                        .color(text_secondary),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .height(Length::Fixed(90.0))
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
        } else {
            crate::loading::markdown_image(
                self.palette,
                ctx.loading_phase,
                t(loc, "Loading image..."),
            )
        };

        let open_path = img_ref.path.clone();
        let folder_path = img_ref.path.clone();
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
                        Icon::FolderOpen.view(12.5, text_secondary),
                        text(t(loc, "Show in folder")).size(12).color(text_secondary),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::ShowInFolder(folder_path))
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
                button(text(t(loc, "Open")).size(12).color(accent))
                    .on_press(Message::OpenLocalFile(open_path))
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
            .max_width(520.0)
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

    pub(super) fn render_local_file_chips<'a>(&self, files: &[LocalFileRef]) -> Element<'a, Message> {
        let bg_card = self.palette.bg_composer;
        let bg_hover = self.palette.bg_hover;
        let accent = self.palette.accent;
        let border_col = self.palette.border;
        let text_primary = self.palette.text_primary;
        let text_secondary = self.palette.text_secondary;

        let mut chips: Vec<Element<'a, Message>> = Vec::with_capacity(files.len());
        for f in files {
            let ext = f
                .path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_uppercase())
                .unwrap_or_default();
            let label = f.label.clone();
            let open_path = f.path.clone();
            let folder_path = f.path.clone();
            let copy_path = f.path.clone();

            let mut main_row = row![Icon::AttachFile.view(13.5, accent)]
                .spacing(6)
                .align_y(Alignment::Center);
            if !ext.is_empty() && ext.len() <= 6 {
                main_row = main_row.push(
                    container(text(ext).size(10.0).font(font_medium()).color(accent))
                        .padding([1, 5])
                        .style(move |_| container::Style {
                            background: Some(Background::Color(bg_hover)),
                            border: Border {
                                radius: 5.0.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        }),
                );
            }
            main_row = main_row.push(
                text(label)
                    .size(12.5)
                    .font(font_medium())
                    .color(text_primary),
            );

            let open_btn = button(main_row)
                .on_press(Message::OpenLocalFile(open_path))
                .padding([6, 10])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if hovered {
                            bg_hover
                        } else {
                            bg_card
                        })),
                        text_color: text_primary,
                        border: Border {
                            radius: iced::border::Radius {
                                top_left: 10.0,
                                bottom_left: 10.0,
                                top_right: 0.0,
                                bottom_right: 0.0,
                            },
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                });

            let folder_btn = button(Icon::FolderOpen.view(13.0, text_secondary))
                .on_press(Message::ShowInFolder(folder_path))
                .padding([6, 7])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if hovered {
                            bg_hover
                        } else {
                            bg_card
                        })),
                        text_color: text_secondary,
                        ..button::Style::default()
                    }
                });

            let copy_btn = button(Icon::Copy.view(12.5, text_secondary))
                .on_press(Message::CopyLocalPath(copy_path))
                .padding([6, 8])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if hovered {
                            bg_hover
                        } else {
                            bg_card
                        })),
                        text_color: text_secondary,
                        border: Border {
                            radius: iced::border::Radius {
                                top_left: 0.0,
                                bottom_left: 0.0,
                                top_right: 10.0,
                                bottom_right: 10.0,
                            },
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                });

            let chip = container(
                row![open_btn, folder_btn, copy_btn]
                    .spacing(0)
                    .align_y(Alignment::Center),
            )
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_card)),
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: border_col,
                },
                ..container::Style::default()
            });
            chips.push(chip.into());
        }

        iced::widget::Row::with_children(chips)
            .spacing(8)
            .wrap()
            .into()
    }
}
