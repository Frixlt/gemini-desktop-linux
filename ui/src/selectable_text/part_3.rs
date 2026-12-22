#![allow(unused_imports)]
use super::*;
use std::borrow::Cow;
use std::cell::RefCell;
use std::time::{Duration, Instant};

use iced::advanced::clipboard::{Clipboard, Kind as ClipboardKind};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::text::{
    self, Alignment, Hit, LineHeight, Paragraph as _, Shaping, Span, Wrapping,
};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Shell, Text};
use iced::alignment;
use iced::keyboard::{self, Key};
use iced::mouse;
use iced::{
    Border, Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Renderer, Size, Theme,
    Vector,
};


impl<Link, Message> Widget<Message, Theme, Renderer> for SelectableRich<'_, Link, Message>
where
    Link: Clone + 'static,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State<Link, <Renderer as text::Renderer>::Paragraph>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::<Link, <Renderer as text::Renderer>::Paragraph>::default())
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: self.width,
            height: self.height,
        }
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree
            .state
            .downcast_mut::<State<Link, <Renderer as text::Renderer>::Paragraph>>();

        layout::sized(limits, self.width, self.height, |limits| {
            let bounds = limits.max();
            let size = self.size.unwrap_or_else(|| text::Renderer::default_size(renderer));
            let font = self.font.unwrap_or_else(|| text::Renderer::default_font(renderer));
            let default_line_h = self.line_height.to_absolute(size).0;

            let spans_slice = self.spans.as_ref();
            let spans_changed = state.source_spans != spans_slice;
            let style_changed = state.last_size != size
                || state.last_font != font
                || state.last_line_height != self.line_height
                || state.last_wrapping != self.wrapping;
            let bounds_changed = (state.last_bounds.width - bounds.width).abs() > 0.5
                || (state.last_bounds.height - bounds.height).abs() > 0.5;

            if spans_changed {
                state.source_spans = spans_slice.iter().cloned().map(Span::to_static).collect();
                state.selection = None;
                state.dragging = false;
                state.hovered_link = None;
                state.pressed_link = None;

                let split = split_spans_into_lines(spans_slice);
                state.lines = split
                    .into_iter()
                    .map(|(line_spans, raw_text)| {
                        let paragraph = <Renderer as text::Renderer>::Paragraph::with_spans(Text {
                            content: line_spans.as_slice(),
                            bounds,
                            size,
                            line_height: self.line_height,
                            font,
                            align_x: self.align_x,
                            align_y: self.align_y,
                            shaping: Shaping::Advanced,
                            wrapping: self.wrapping,
                        });
                        LineEntry {
                            spans: line_spans,
                            raw_text,
                            paragraph,
                            y_offset: 0.0,
                            height: default_line_h,
                            sel_cache_range: None,
                            sel_cache_rects: Vec::new(),
                        }
                    })
                    .collect();
            } else if style_changed {
                for line in &mut state.lines {
                    line.paragraph = <Renderer as text::Renderer>::Paragraph::with_spans(Text {
                        content: line.spans.as_slice(),
                        bounds,
                        size,
                        line_height: self.line_height,
                        font,
                        align_x: self.align_x,
                        align_y: self.align_y,
                        shaping: Shaping::Advanced,
                        wrapping: self.wrapping,
                    });
                    line.sel_cache_range = None;
                }
            } else if bounds_changed {
                for line in &mut state.lines {
                    line.paragraph.resize(bounds);
                    line.sel_cache_range = None;
                }
            }

            state.last_bounds = bounds;
            state.last_size = size;
            state.last_font = font;
            state.last_line_height = self.line_height;
            state.last_wrapping = self.wrapping;

            let mut total_w = 0.0_f32;
            let mut y = 0.0_f32;
            for line in &mut state.lines {
                line.y_offset = y;
                let min_b = line.paragraph.min_bounds();
                let h = if line.raw_text.is_empty() {
                    default_line_h
                } else {
                    min_b.height.max(default_line_h)
                };
                line.height = h;
                total_w = total_w.max(min_b.width);
                y += h;
            }

            Size::new(total_w, y)
        })
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        defaults: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if !bounds.intersects(viewport) {
            return;
        }

        let state = tree
            .state
            .downcast_ref::<State<Link, <Renderer as text::Renderer>::Paragraph>>();

        let text_color = self.color.unwrap_or(defaults.text_color);
        let sel_ordered = state
            .selection
            .filter(|s| !s.is_empty())
            .map(Selection::ordered);

        for (line_idx, line) in state.lines.iter().enumerate() {
            let line_pos = Point::new(bounds.x, bounds.y + line.y_offset);
            let line_bounds = Rectangle::new(line_pos, Size::new(bounds.width, line.height));
            if !line_bounds.intersects(viewport) {
                continue;
            }

            let translation = line_pos - Point::ORIGIN;

            // 1. Span background (inline code, etc.)
            for (span_idx, span) in line.spans.iter().enumerate() {
                if let Some(highlight) = span.highlight {
                    for r in line.paragraph.span_bounds(span_idx) {
                        let padded = Rectangle::new(
                            r.position() - Vector::new(span.padding.left, span.padding.top),
                            r.size() + Size::new(span.padding.x(), span.padding.y()),
                        );
                        renderer::Renderer::fill_quad(
                            renderer,
                            renderer::Quad {
                                bounds: padded + translation,
                                border: highlight.border,
                                ..Default::default()
                            },
                            highlight.background,
                        );
                    }
                }
            }

            // 2. Text selection highlight rectangles
            if let Some((start, end)) = sel_ordered
                && line_idx >= start.line
                && line_idx <= end.line
            {
                for r in &line.sel_cache_rects {
                    renderer::Renderer::fill_quad(
                        renderer,
                        renderer::Quad {
                            bounds: *r + translation,
                            border: Border {
                                radius: 2.0.into(),
                                ..Border::default()
                            },
                            ..Default::default()
                        },
                        self.selection_color,
                    );
                }
            }

            // 3. Underline, strikethrough, and hovered link underline
            for (span_idx, span) in line.spans.iter().enumerate() {
                let is_hovered_link = self.on_link_click.is_some()
                    && state.hovered_link == Some((line_idx, span_idx));
                if span.underline || span.strikethrough || is_hovered_link {
                    let size = span
                        .size
                        .or(self.size)
                        .unwrap_or_else(|| text::Renderer::default_size(renderer));
                    let lh = span.line_height.unwrap_or(self.line_height).to_absolute(size);
                    let col = span.color.unwrap_or(text_color);
                    let baseline =
                        translation + Vector::new(0.0, size.0 + (lh.0 - size.0) / 2.0);
                    let regions = line.paragraph.span_bounds(span_idx);
                    if span.underline || is_hovered_link {
                        for r in &regions {
                            renderer::Renderer::fill_quad(
                                renderer,
                                renderer::Quad {
                                    bounds: Rectangle::new(
                                        r.position() + baseline - Vector::new(0.0, size.0 * 0.08),
                                        Size::new(r.width, 1.0),
                                    ),
                                    ..Default::default()
                                },
                                col,
                            );
                        }
                    }
                    if span.strikethrough {
                        for r in &regions {
                            renderer::Renderer::fill_quad(
                                renderer,
                                renderer::Quad {
                                    bounds: Rectangle::new(
                                        r.position() + baseline - Vector::new(0.0, size.0 / 2.0),
                                        Size::new(r.width, 1.0),
                                    ),
                                    ..Default::default()
                                },
                                col,
                            );
                        }
                    }
                }
            }

            // 4. Render actual text paragraphs
            text::Renderer::fill_paragraph(
                renderer,
                &line.paragraph,
                line_pos,
                text_color,
                *viewport,
            );
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.handle_update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree
            .state
            .downcast_ref::<State<Link, <Renderer as text::Renderer>::Paragraph>>();
        if state.hovered_link.is_some() && !state.dragging {
            mouse::Interaction::Pointer
        } else if state.dragging || cursor.is_over(layout.bounds()) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::None
        }
    }
}
