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
    pub(super) fn render_items<'a>(
        &self,
        settings: markdown::Settings,
        items: &'a [markdown::Item],
        depth: usize,
        code_cursor: &mut usize,
    ) -> Element<'a, Message>
    where
        'p: 'a,
    {
        let blocks: Vec<Element<'a, Message>> = items
            .iter()
            .enumerate()
            .map(|(idx, item)| self.render_item(settings, item, idx, depth, code_cursor))
            .collect();

        let col = column(blocks).spacing(settings.spacing);
        if self.in_table {
            col.into()
        } else {
            col.width(Fill).into()
        }
    }

    pub(super) fn render_item<'a>(
        &self,
        settings: markdown::Settings,
        item: &'a markdown::Item,
        index: usize,
        depth: usize,
        code_cursor: &mut usize,
    ) -> Element<'a, Message>
    where
        'p: 'a,
    {
        match item {
            markdown::Item::Image { url, title, alt } => {
                self.render_image(settings, url, title, alt)
            }
            markdown::Item::Heading(level, text_item) => {
                self.render_heading(settings, level, text_item, index)
            }
            markdown::Item::Paragraph(text_item) => self.render_paragraph(settings, text_item),
            markdown::Item::CodeBlock {
                language,
                code,
                lines,
            } => {
                let code_idx = *code_cursor;
                *code_cursor += 1;
                self.render_code_block(settings, language.as_deref(), code, lines, code_idx)
            }
            markdown::Item::List {
                start: None,
                bullets,
            } => self.render_unordered_list(settings, bullets, depth, code_cursor),
            markdown::Item::List {
                start: Some(start),
                bullets,
            } => self.render_ordered_list(settings, *start, bullets, depth, code_cursor),
            markdown::Item::Quote(contents) => self.render_quote(settings, contents, depth, code_cursor),
            markdown::Item::Rule => self.render_rule(),
            markdown::Item::Table { columns, rows } => self.render_table(settings, columns, rows),
        }
    }

/// Post-processes `iced::widget::markdown::Text::spans` to refine inline code size, shading padding, emphasis color, and citation link tone.
    pub(super) fn styled_spans(
        &self,
        text_item: &markdown::Text,
        style: markdown::Style,
        base_size: f32,
        is_heading: bool,
    ) -> Vec<iced::widget::text::Span<'static, markdown::Uri>> {
        let strong_color = self.palette.text_strong;
        let inline_code_size = Pixels((base_size - 1.0).max(12.0));
        let citation_color = mix_color(self.palette.text_secondary, self.palette.accent, 0.28);
        let citation_size = Pixels((base_size - 0.8).max(12.0));

        let mut spans: Vec<_> = text_item.spans(style).to_vec();
        for i in 0..spans.len() {
            if spans[i].highlight.is_some() {
                spans[i].size = Some(inline_code_size);
                spans[i].padding = inline_code_padding_for_span(&spans, i);
                if spans[i].link.is_some() {
                    spans[i].color = Some(self.palette.accent);
                    spans[i].underline = true;
                }
            } else if spans[i].link.is_some()
                && !is_heading
                && is_parenthesized_citation_span(&spans, i)
            {
                spans[i].color = Some(citation_color);
                spans[i].size = Some(citation_size);
            } else if spans[i].link.is_some() {
                // Match the original app: render regular hyperlinks blue and underlined.
                spans[i].underline = true;
            } else if !is_heading
                && spans[i].link.is_none()
                && spans[i].color.is_none()
                && spans[i].font.is_some_and(|f| f.weight == Weight::Bold)
            {
                spans[i].color = Some(strong_color);
            }
        }
        spans
    }

    pub(super) fn render_paragraph<'a>(
        &self,
        settings: markdown::Settings,
        text_item: &markdown::Text,
    ) -> Element<'a, Message> {
        let spans = self.styled_spans(text_item, settings.style, settings.text_size.0, false);
        let line_h = if self.in_table {
            TABLE_CELL_LINE_HEIGHT
        } else {
            BODY_LINE_HEIGHT
        };
        let mut rt = crate::selectable_text::selectable_rich_text(spans)
            .size(settings.text_size)
            .line_height(text::LineHeight::Relative(line_h))
            .color(self.palette.text_primary)
            .selection_color(self.palette.bg_active)
            .wrapping(text::Wrapping::WordOrGlyph)
            .on_link_click(sanitize_link_click)
            .width(Fill);
        if let Some(ax) = self.table_align {
            rt = rt.align_x(ax);
        }
        rt.into()
    }

    pub(super) fn render_heading<'a>(
        &self,
        settings: markdown::Settings,
        level: &'a markdown::HeadingLevel,
        text_item: &'a markdown::Text,
        index: usize,
    ) -> Element<'a, Message> {
        let (size, heading_font, top_pad, bottom_pad) = match level {
            markdown::HeadingLevel::H1 => (settings.h1_size, font_bold(), 18.0, 4.0),
            markdown::HeadingLevel::H2 => (settings.h2_size, font_bold(), 16.0, 2.0),
            markdown::HeadingLevel::H3 => (settings.h3_size, font_semibold(), 14.0, 2.0),
            markdown::HeadingLevel::H4 => (settings.h4_size, font_semibold(), 10.0, 0.0),
            markdown::HeadingLevel::H5 => (settings.h5_size, font_semibold(), 8.0, 0.0),
            markdown::HeadingLevel::H6 => (settings.h6_size, font_semibold(), 8.0, 0.0),
        };

        let heading_style = markdown::Style {
            font: heading_font,
            ..settings.style
        };
        let spans = self.styled_spans(text_item, heading_style, size.0, true);

        let rt = crate::selectable_text::selectable_rich_text(spans)
            .size(size)
            .line_height(text::LineHeight::Relative(HEADING_LINE_HEIGHT))
            .color(self.palette.text_strong)
            .selection_color(self.palette.bg_active)
            .wrapping(text::Wrapping::WordOrGlyph)
            .on_link_click(sanitize_link_click);

        let top = if index > 0 { top_pad } else { 0.0 };
        let content: Element<'a, Message> = if self.in_table {
            rt.into()
        } else {
            rt.width(Fill).into()
        };

        let wrap = container(content).padding(Padding {
            top,
            right: 0.0,
            bottom: bottom_pad,
            left: 0.0,
        });
        if self.in_table {
            wrap.into()
        } else {
            wrap.width(Fill).into()
        }
    }

    pub(super) fn render_unordered_list<'a>(
        &self,
        settings: markdown::Settings,
        bullets: &'a [markdown::Bullet],
        depth: usize,
        code_cursor: &mut usize,
    ) -> Element<'a, Message>
    where
        'p: 'a,
    {
        let first_line_h = settings.text_size.0 * BODY_LINE_HEIGHT;
        let marker_color = if depth == 0 {
            self.palette.text_primary
        } else {
            self.palette.text_secondary
        };

        let item_spacing = match depth {
            0 => 14.0,
            1 => 10.0,
            _ => 8.0,
        };
        let inner_spacing = if depth == 0 { 10.0 } else { 8.0 };
        let child_settings = markdown::Settings {
            spacing: inner_spacing.into(),
            ..settings
        };

        let rows: Vec<Element<'a, Message>> = bullets
            .iter()
            .map(|bullet| {
                let (marker, bullet_items): (Element<'a, Message>, &'a [markdown::Item]) =
                    match bullet {
                        markdown::Bullet::Point { items } => {
                            let dot: Element<'a, Message> = match depth {
                                0 => container(space::horizontal())
                                    .width(Length::Fixed(5.5))
                                    .height(Length::Fixed(5.5))
                                    .style(move |_| container::Style {
                                        background: Some(Background::Color(marker_color)),
                                        border: Border {
                                            radius: 3.0.into(),
                                            ..Border::default()
                                        },
                                        ..container::Style::default()
                                    })
                                    .into(),
                                1 => container(space::horizontal())
                                    .width(Length::Fixed(6.0))
                                    .height(Length::Fixed(6.0))
                                    .style(move |_| container::Style {
                                        background: None,
                                        border: Border {
                                            radius: 3.0.into(),
                                            width: 1.3,
                                            color: marker_color,
                                        },
                                        ..container::Style::default()
                                    })
                                    .into(),
                                _ => container(space::horizontal())
                                    .width(Length::Fixed(4.5))
                                    .height(Length::Fixed(4.5))
                                    .style(move |_| container::Style {
                                        background: Some(Background::Color(marker_color)),
                                        border: Border {
                                            radius: 1.0.into(),
                                            ..Border::default()
                                        },
                                        ..container::Style::default()
                                    })
                                    .into(),
                            };

                            let marker_slot = container(dot)
                                .width(Length::Fixed(16.0))
                                .height(Length::Fixed(first_line_h))
                                .center_x(Length::Fixed(16.0))
                                .center_y(Length::Fixed(first_line_h))
                                .into();
                            (marker_slot, items.as_slice())
                        }
                        markdown::Bullet::Task { items, done } => {
                            let cb = container(checkbox(*done).size(settings.text_size))
                                .width(Length::Fixed(18.0))
                                .height(Length::Fixed(first_line_h))
                                .center_y(Length::Fixed(first_line_h))
                                .into();
                            (cb, items.as_slice())
                        }
                    };

                let body = self.render_items(child_settings, bullet_items, depth + 1, code_cursor);
                let r = row![marker, body]
                    .spacing(8.0)
                    .align_y(Alignment::Start);

                if self.in_table {
                    r.into()
                } else {
                    r.width(Fill).into()
                }
            })
            .collect();

        let pad = if depth == 0 {
            Padding {
                top: 2.0,
                right: 0.0,
                bottom: 2.0,
                left: 6.0,
            }
        } else {
            Padding {
                top: 4.0,
                right: 0.0,
                bottom: 2.0,
                left: 4.0,
            }
        };

        let list_col = column(rows).spacing(item_spacing).padding(pad);
        if self.in_table {
            list_col.into()
        } else {
            list_col.width(Fill).into()
        }
    }

    pub(super) fn render_ordered_list<'a>(
        &self,
        settings: markdown::Settings,
        start: u64,
        bullets: &'a [markdown::Bullet],
        depth: usize,
        code_cursor: &mut usize,
    ) -> Element<'a, Message>
    where
        'p: 'a,
    {
        let max_num = start.saturating_add(bullets.len() as u64).max(1);
        let digits = ((max_num as f32).log10().floor() as usize) + 1;
        let num_width = match digits {
            1 => 22.0,
            2 => 30.0,
            _ => 38.0,
        };

        let item_spacing = if depth == 0 { 12.0 } else { 10.0 };
        let inner_spacing = if depth == 0 { 10.0 } else { 8.0 };
        let child_settings = markdown::Settings {
            spacing: inner_spacing.into(),
            ..settings
        };
        let num_color = self.palette.text_secondary;

        let rows: Vec<Element<'a, Message>> = bullets
            .iter()
            .enumerate()
            .map(|(i, bullet)| {
                let bullet_items = match bullet {
                    markdown::Bullet::Point { items } | markdown::Bullet::Task { items, .. } => {
                        items.as_slice()
                    }
                };
                let number = text(format!("{}.", start.saturating_add(i as u64)))
                    .size(settings.text_size)
                    .line_height(text::LineHeight::Relative(BODY_LINE_HEIGHT))
                    .font(font_medium())
                    .color(num_color)
                    .align_x(alignment::Horizontal::Right)
                    .width(Length::Fixed(num_width));

                let body = self.render_items(child_settings, bullet_items, depth + 1, code_cursor);
                let r = row![number, body]
                    .spacing(8.0)
                    .align_y(Alignment::Start);

                if self.in_table {
                    r.into()
                } else {
                    r.width(Fill).into()
                }
            })
            .collect();

        let pad = Padding {
            top: if depth == 0 { 2.0 } else { 4.0 },
            right: 0.0,
            bottom: 2.0,
            left: if depth == 0 { 2.0 } else { 4.0 },
        };

        let list_col = column(rows).spacing(item_spacing).padding(pad);
        if self.in_table {
            list_col.into()
        } else {
            list_col.width(Fill).into()
        }
    }
}
