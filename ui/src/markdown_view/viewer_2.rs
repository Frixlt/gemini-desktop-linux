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

    pub(super) fn render_code_block<'a>(
        &self,
        settings: markdown::Settings,
        language: Option<&'a str>,
        code: &'a str,
        lines: &'a [markdown::Text],
        code_idx: usize,
    ) -> Element<'a, Message> {
        let bg_code_header = self.palette.bg_code_header;
        let lang_label = language
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("code");
        let copy_msg = if self.in_table {
            Message::CopyText(code.to_string())
        } else {
            Message::CopyMarkdownCode(self.copy_target, self.block_idx, code_idx)
        };
        let text_code = self.palette.text_code;
        let is_dark = self.palette.is_dark;
        let (fg_code_header, lang_color) = if is_dark {
            (
                Color::from_rgb(0.84, 0.88, 0.94),
                Color::from_rgb(0.68, 0.74, 0.84),
            )
        } else {
            (self.palette.text_primary, self.palette.text_secondary)
        };
        // Translucent overlay on the code surface: lighter in dark mode, darker in light mode.
        let overlay = move |alpha: f32| {
            if is_dark {
                Color::from_rgba(1.0, 1.0, 1.0, alpha)
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, alpha * 0.65)
            }
        };

        let header = container(
            row![
                text(lang_label)
                    .size(12)
                    .font(font_medium())
                    .color(lang_color),
                space::horizontal(),
                button(
                    row![
                        Icon::Copy.view(13.0, fg_code_header),
                        text(t(self.locale, "Copy")).size(12).color(fg_code_header),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .on_press(copy_msg)
                .padding([4, 10])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(overlay(if hovered {
                            0.14
                        } else {
                            0.06
                        }))),
                        text_color: text_code,
                        border: Border {
                            radius: 6.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }),
            ]
            .align_y(Alignment::Center),
        )
        .padding([7, 14])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_code_header)),
            border: Border {
                radius: iced::border::Radius {
                    top_left: 12.0,
                    top_right: 12.0,
                    bottom_right: 0.0,
                    bottom_left: 0.0,
                },
                ..Border::default()
            },
            ..container::Style::default()
        });

        // Batch lines in 40-line chunks to cut per-line widget overhead in large code blocks.
        const CODE_CHUNK_LINES: usize = 40;
        let code_lines = if lines.is_empty() {
            column![
                text(" ")
                    .font(settings.style.code_block_font)
                    .size(settings.code_size)
                    .line_height(text::LineHeight::Relative(CODE_LINE_HEIGHT))
            ]
            .spacing(0)
        } else {
            column(lines.chunks(CODE_CHUNK_LINES).map(|chunk| {
                let mut merged: Vec<text::Span<'a, markdown::Uri>> =
                    Vec::with_capacity(chunk.len() * 3);
                for (i, line) in chunk.iter().enumerate() {
                    if i > 0 {
                        merged.push(text::Span::new("\n"));
                    }
                    let spans = line.spans(settings.style);
                    let is_blank = spans.is_empty()
                        || spans.iter().all(|sp| sp.text.is_empty() || sp.text == "\n");
                    if is_blank {
                        merged.push(text::Span::new(" "));
                    } else if is_dark {
                        merged.extend(spans.iter().cloned());
                    } else {
                        // iced's syntax highlighting is dark-only (Base16 Ocean), so remap token colors on light surfaces.
                        merged.extend(spans.iter().map(|sp| {
                            let mut sp = sp.clone();
                            sp.color = sp.color.map(|c| light_code_token_color(c, text_code));
                            sp
                        }));
                    }
                }
                crate::selectable_text::selectable_rich_text(merged)
                    .on_link_click(sanitize_link_click)
                    .font(settings.style.code_block_font)
                    .size(settings.code_size)
                    .line_height(text::LineHeight::Relative(CODE_LINE_HEIGHT))
                    .color(text_code)
                    .selection_color(self.palette.bg_active)
                    .into()
            }))
            .spacing(0)
        };

        // Add extra right/bottom padding so long lines don't hug the border and the horizontal scrollbar doesn't cover the last line.
        // Keep half the horizontal padding outside the scrollable so the thumb doesn't cut into the rounded corners.
        let body = container(
            scrollable(container(code_lines).padding(Padding {
                top: 12.0,
                right: 14.0,
                bottom: 17.0,
                left: 8.0,
            }))
            .width(Fill)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::default()
                    .width(5)
                    .scroller_width(5)
                    .margin(3),
            ))
            .style(move |_, status| AppTheme::overflow_scrollable_style_with_fg(text_code, status)),
        )
        .padding(Padding {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 8.0,
        })
        .width(Fill);

        let header_divider = container(space::horizontal())
            .width(Fill)
            .height(Length::Fixed(1.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(overlay(0.08))),
                ..container::Style::default()
            });

        let bg_code = self.palette.bg_code;
        let border_col = self.palette.border_subtle;
        container(column![header, header_divider, body].width(Fill))
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_code)),
                border: Border {
                    radius: 12.0.into(),
                    width: 1.0,
                    color: border_col,
                },
                ..container::Style::default()
            })
            .into()
    }

    pub(super) fn render_quote<'a>(
        &self,
        settings: markdown::Settings,
        contents: &'a [markdown::Item],
        depth: usize,
        code_cursor: &mut usize,
    ) -> Element<'a, Message>
    where
        'p: 'a,
    {
        let bar_color = self.palette.accent;
        let bg_color = self.palette.bg_thought;
        let quote_settings = markdown::Settings {
            spacing: 10.0.into(),
            ..settings
        };

        let inner = self.render_items(quote_settings, contents, depth, code_cursor);
        let row_view = row![
            container(space::vertical().height(Fill))
                .width(Length::Fixed(3.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(bar_color)),
                    border: Border {
                        radius: 2.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }),
            inner,
        ]
        .spacing(12)
        .height(Length::Shrink);

        let row_view = if self.in_table {
            row_view
        } else {
            row_view.width(Fill)
        };

        container(row_view)
            .padding([10, 14])
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_color)),
                border: Border {
                    radius: 8.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into()
    }

    pub(super) fn render_rule<'a>(&self) -> Element<'a, Message> {
        let line_color = self.palette.border;
        container(
            container(space::horizontal())
                .width(Fill)
                .height(Length::Fixed(1.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(line_color)),
                    ..container::Style::default()
                }),
        )
        .padding([8, 0])
        .width(Fill)
        .into()
    }
}
