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

    pub(super) fn render_canvas_card<'a>(
        &self,
        canvas_idx: usize,
        ctx: &RenderContext<'a>,
    ) -> Element<'a, Message> {
        let loc = self.locale;
        let bg_card = self.palette.bg_composer;
        let bg_hover = self.palette.bg_hover;
        let accent = self.palette.accent;
        let accent_soft = self.palette.accent_soft;
        let border_col = self.palette.border;
        let text_strong = self.palette.text_strong;
        let text_secondary = self.palette.text_secondary;

        let art_opt = ctx.artifacts.get(canvas_idx);
        let resolved_idx = canvas_idx;

        let Some(art) = art_opt else {
            return container(
                row![
                    Icon::Canvas.view(16.0, accent),
                    text(t(loc, "Canvas doc"))
                        .size(13.5)
                        .font(font_medium())
                        .color(text_strong),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([12, 16])
            .max_width(460.0)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_card)),
                border: Border {
                    radius: 14.0.into(),
                    width: 1.0,
                    color: border_col,
                },
                ..container::Style::default()
            })
            .into();
        };

        let title = if art.title.trim().is_empty() {
            t(loc, "Canvas doc").to_string()
        } else {
            art.title.clone()
        };
        let meta = ctx
            .artifact_metas
            .get(canvas_idx)
            .copied()
            .unwrap_or_else(|| ArtifactRenderMeta::from_artifact(art));
        let line_count = meta.line_count;
        let is_md = meta.is_markdown;
        let lang_label = if !art.language.is_empty() {
            art.language.as_str()
        } else if is_md {
            "Markdown"
        } else {
            ""
        };
        let meta_sub = if !lang_label.is_empty() && line_count > 0 {
            match loc {
                crate::i18n::Locale::Ko => crate::i18n::ko_fmt2("canvas_lang_lines", lang_label, &line_count.to_string()),
                crate::i18n::Locale::En => format!("Canvas · {} · {} lines", lang_label, line_count),
                crate::i18n::Locale::Ja => format!("Canvas · {} · {}行", lang_label, line_count),
                crate::i18n::Locale::Zh => format!("Canvas · {} · {} 行", lang_label, line_count),
                crate::i18n::Locale::Ru => format!("Canvas · {} · {} строк", lang_label, line_count),
            }
        } else if !lang_label.is_empty() {
            format!("Canvas · {}", lang_label)
        } else if line_count > 0 {
            match loc {
                crate::i18n::Locale::Ko => crate::i18n::ko_fmt1("canvas_lines", &line_count.to_string()),
                crate::i18n::Locale::En => format!("Canvas · {} lines", line_count),
                crate::i18n::Locale::Ja => format!("Canvas · {}行", line_count),
                crate::i18n::Locale::Zh => format!("Canvas · {} 行", line_count),
                crate::i18n::Locale::Ru => format!("Canvas · {} строк", line_count),
            }
        } else {
            "Canvas".to_string()
        };

        let icon_badge = container(Icon::Canvas.view(18.0, accent))
            .width(Length::Fixed(36.0))
            .height(Length::Fixed(36.0))
            .center(Length::Fixed(36.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(accent_soft)),
                border: Border {
                    radius: 10.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            });

        let mut actions = row![].spacing(6).align_y(Alignment::Center);
        if !art.content.is_empty() {
            let open_label = if is_md {
                t(loc, "View document")
            } else {
                t(loc, "View code")
            };
            actions = actions.push(
                button(text(open_label).size(12).color(text_strong))
                    .on_press(Message::OpenCanvasPreview(ctx.message_idx, resolved_idx))
                    .padding([6, 12])
                    .style(move |_, status| {
                        let hovered = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if hovered {
                                bg_hover
                            } else {
                                accent_soft
                            })),
                            text_color: text_strong,
                            border: Border {
                                radius: 10.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }
                    }),
            );
        }

        if meta.is_html && !art.content.is_empty() {
            actions = actions.push(
                button(text(t(loc, "Run in browser")).size(12).color(accent))
                    .on_press(Message::RunCanvasHtml(ctx.message_idx, resolved_idx))
                    .padding([6, 12])
                    .style(move |_, status| {
                        let hovered = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if hovered {
                                bg_hover
                            } else {
                                Color::TRANSPARENT
                            })),
                            text_color: accent,
                            border: Border {
                                radius: 10.0.into(),
                                width: 1.0,
                                color: border_col,
                            },
                            ..button::Style::default()
                        }
                    }),
            );
        } else if !art.url.is_empty() {
            actions = actions.push(
                button(text(t(loc, "Open in web")).size(12).color(accent))
                    .on_press(sanitize_link_click(art.url.clone()))
                    .padding([6, 12])
                    .style(move |_, status| {
                        let hovered = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if hovered {
                                bg_hover
                            } else {
                                Color::TRANSPARENT
                            })),
                            text_color: accent,
                            border: Border {
                                radius: 10.0.into(),
                                width: 1.0,
                                color: border_col,
                            },
                            ..button::Style::default()
                        }
                    }),
            );
        }

        container(
            row![
                icon_badge,
                column![
                    text(title)
                        .size(14)
                        .font(font_semibold())
                        .color(text_strong),
                    text(meta_sub).size(12).color(text_secondary),
                ]
                .spacing(2),
                space::horizontal(),
                actions,
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding([12, 16])
        .max_width(580.0)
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

    pub(super) fn render_image<'a>(
        &self,
        settings: markdown::Settings,
        url: &'a markdown::Uri,
        title: &'a str,
        alt: &markdown::Text,
    ) -> Element<'a, Message> {
        let label = if !title.trim().is_empty() {
            title.to_string()
        } else {
            let alt_str: String = alt
                .spans(settings.style)
                .iter()
                .map(|sp| sp.text.as_ref())
                .collect();
            if alt_str.trim().is_empty() {
                url.clone()
            } else {
                alt_str
            }
        };
        let bg = self.palette.bg_chip;
        let bg_hover = self.palette.bg_hover;
        let border_col = self.palette.border_subtle;
        let fg = self.palette.accent;

        button(
            row![
                Icon::Image.view(14.0, fg),
                text(label).size(13).color(fg),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .on_press(sanitize_link_click(url.clone()))
        .padding([6, 12])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if hovered { bg_hover } else { bg })),
                text_color: fg,
                border: Border {
                    radius: 8.0.into(),
                    width: 1.0,
                    color: border_col,
                },
                ..button::Style::default()
            }
        })
        .into()
    }
}
