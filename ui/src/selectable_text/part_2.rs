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


/// Splits the byte range `[sel_start, sel_end)` into dedicated span(s) so `Paragraph::span_bounds`
/// yields pixel-accurate highlight rectangles even with line wrapping and proportional fonts.
#[allow(clippy::too_many_arguments)]
pub(super) fn compute_line_selection_rects<Link: Clone, P: text::Paragraph<Font = Font>>(
    entry: &mut LineEntry<Link, P>,
    sel_start: usize,
    sel_end: usize,
    bounds: Size,
    size: Pixels,
    font: Font,
    line_height: LineHeight,
    align_x: Alignment,
    align_y: alignment::Vertical,
    wrapping: Wrapping,
) -> &[Rectangle] {
    let s = clamp_char_boundary(&entry.raw_text, sel_start);
    let e = clamp_char_boundary(&entry.raw_text, sel_end);
    if s >= e || entry.raw_text.is_empty() {
        entry.sel_cache_range = None;
        entry.sel_cache_rects.clear();
        return &entry.sel_cache_rects;
    }
    if entry.sel_cache_range == Some((s, e)) {
        return &entry.sel_cache_rects;
    }

    // Split spans into [before (0), selected (1..=N), after].
    // Collect span indices belonging to the selection and merge their span_bounds.
    let mut split_spans: Vec<Span<'_, (), Font>> = Vec::with_capacity(entry.spans.len() + 2);
    let mut selected_indices: Vec<usize> = Vec::new();
    let mut offset = 0usize;

    for sp in &entry.spans {
        let txt = sp.text.as_ref();
        let len = txt.len();
        let sp_start = offset;
        let sp_end = offset + len;
        offset = sp_end;

        let make_span = |sub: &str| -> Span<'_, (), Font> {
            let mut ns = Span::new(Cow::Owned(sub.to_string()));
            ns.size = sp.size;
            ns.line_height = sp.line_height;
            ns.font = sp.font;
            ns
        };

        if sp_end <= s || sp_start >= e {
            split_spans.push(make_span(txt));
        } else {
            let local_s = clamp_char_boundary(txt, s.saturating_sub(sp_start));
            let local_e = clamp_char_boundary(txt, e.saturating_sub(sp_start));
            if local_s > 0 {
                split_spans.push(make_span(&txt[..local_s]));
            }
            if local_s < local_e {
                let idx = split_spans.len();
                split_spans.push(make_span(&txt[local_s..local_e]));
                selected_indices.push(idx);
            }
            if local_e < len {
                split_spans.push(make_span(&txt[local_e..]));
            }
        }
    }

    let para = P::with_spans(Text {
        content: split_spans.as_slice(),
        bounds,
        size,
        line_height,
        font,
        align_x,
        align_y,
        shaping: Shaping::Advanced,
        wrapping,
    });

    let mut rects = Vec::new();
    for idx in selected_indices {
        rects.extend(para.span_bounds(idx));
    }
    entry.sel_cache_range = Some((s, e));
    entry.sel_cache_rects = rects;
    &entry.sel_cache_rects
}
pub(super) fn hit_cursor_in_lines<Link, P: text::Paragraph>(
    lines: &[LineEntry<Link, P>],
    rel: Point,
) -> Option<TextCursor> {
    if lines.is_empty() {
        return None;
    }
    if rel.y < 0.0 {
        return Some(TextCursor { line: 0, byte: 0 });
    }
    let last_idx = lines.len() - 1;
    let last = &lines[last_idx];
    if rel.y >= last.y_offset + last.height {
        return Some(TextCursor {
            line: last_idx,
            byte: last.raw_text.len(),
        });
    }

    let mut line_idx = last_idx;
    for (i, line) in lines.iter().enumerate() {
        if rel.y < line.y_offset + line.height {
            line_idx = i;
            break;
        }
    }

    let line = &lines[line_idx];
    if line.raw_text.is_empty() {
        return Some(TextCursor {
            line: line_idx,
            byte: 0,
        });
    }

    let local_y = (rel.y - line.y_offset).clamp(0.0, (line.height - 0.5).max(0.0));
    let local_pt = Point::new(rel.x.max(0.0), local_y);
    let byte = match line.paragraph.hit_test(local_pt) {
        Some(Hit::CharOffset(idx)) => clamp_char_boundary(&line.raw_text, idx),
        None => {
            if rel.x <= 0.0 {
                0
            } else {
                line.raw_text.len()
            }
        }
    };
    Some(TextCursor {
        line: line_idx,
        byte,
    })
}
