#![allow(unused_imports)]
mod widget_update;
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


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;
mod part_3;
#[allow(unused_imports)]
pub use part_3::*;
mod part_4;
#[allow(unused_imports)]
pub use part_4::*;

pub(super) const MULTI_CLICK_INTERVAL: Duration = Duration::from_millis(400);
pub(super) const MULTI_CLICK_DISTANCE_SQ: f32 = 36.0;
pub(super) const DEFAULT_SELECTION_COLOR: Color = Color::from_rgba(0.26, 0.52, 0.96, 0.32);
pub(super) const MULTI_WIDGET_COPY_WINDOW: Duration = Duration::from_millis(250);
#[derive(Debug, Clone)]
pub(crate) struct SelectionSnapshot {
    pub text: String,
    pub anchor: Point,
    pub viewport_size: Option<Size>,
}
/// Thread-local state coordinating drag selection and unified copy across
/// multiple `SelectableRich` blocks (paragraphs, lists, code blocks).
#[derive(Default)]
pub(super) struct CrossBlockDrag {
    pub(super) active: bool,
    pub(super) moved: bool,
    pub(super) anchor: Point,
    pub(super) focus: Point,
    pub(super) last_copy_at: Option<Instant>,
    pub(super) copy_parts: Vec<(i32, i32, String)>,
    pub(super) last_primary_at: Option<Instant>,
    pub(super) primary_parts: Vec<(i32, i32, String)>,
    pub(super) selection_snapshot: Option<SelectionSnapshot>,
}
thread_local! {
    static CROSS_DRAG: RefCell<CrossBlockDrag> = RefCell::new(CrossBlockDrag::default());
}
pub(crate) fn current_selection_snapshot() -> Option<SelectionSnapshot> {
    CROSS_DRAG.with(|d| d.borrow().selection_snapshot.clone())
}
pub(crate) fn clear_selection_snapshot() {
    CROSS_DRAG.with(|d| {
        d.borrow_mut().selection_snapshot = None;
    });
}
pub(crate) fn set_selection_anchor_in_viewport(anchor: Point, viewport_size: Size) {
    CROSS_DRAG.with(|d| {
        if let Some(snap) = d.borrow_mut().selection_snapshot.as_mut() {
            snap.anchor = anchor;
            snap.viewport_size = Some(viewport_size);
        }
    });
}
pub(super) fn store_selection_snapshot(d: &mut CrossBlockDrag, text: String, anchor: Point) {
    if text.trim().chars().count() >= 2 {
        d.selection_snapshot = Some(SelectionSnapshot {
            text,
            anchor,
            viewport_size: None,
        });
    } else {
        d.selection_snapshot = None;
    }
}
pub(super) fn push_combined_selection(
    last_at: &mut Option<Instant>,
    parts: &mut Vec<(i32, i32, String)>,
    bounds: Rectangle,
    text: String,
) -> String {
    let now = Instant::now();
    if last_at
        .map(|t| now.duration_since(t) > MULTI_WIDGET_COPY_WINDOW)
        .unwrap_or(true)
    {
        parts.clear();
    }
    *last_at = Some(now);
    parts.push((bounds.y.round() as i32, bounds.x.round() as i32, text));
    parts.sort_by_key(|(y, x, _)| (*y / 10, *x));
    let mut out = String::new();
    let mut prev_y: Option<i32> = None;
    for (y, _, s) in parts.iter() {
        if let Some(py) = prev_y
            && (*y - py).abs() > 10
        {
            out.push('\n');
        }
        out.push_str(s);
        prev_y = Some(*y);
    }
    out
}
/// Rich text widget supporting mouse drag selection and `Ctrl+C` (plus Linux Primary
/// clipboard) copy inside chat messages, Markdown, and code blocks.
pub struct SelectableRich<'a, Link, Message>
where
    Link: Clone + 'static,
{
    spans: Cow<'a, [Span<'a, Link, Font>]>,
    size: Option<Pixels>,
    line_height: LineHeight,
    width: Length,
    height: Length,
    font: Option<Font>,
    color: Option<Color>,
    selection_color: Color,
    align_x: Alignment,
    align_y: alignment::Vertical,
    wrapping: Wrapping,
    on_link_click: Option<Box<dyn Fn(Link) -> Message + 'a>>,
}
pub fn selectable_text<'a, Message: 'a>(
    content: impl Into<Cow<'a, str>>,
) -> SelectableRich<'a, (), Message> {
    let span = Span::new(content.into());
    SelectableRich::with_spans(vec![span])
}
pub fn selectable_rich_text<'a, Link, Message>(
    spans: impl Into<Cow<'a, [Span<'a, Link, Font>]>>,
) -> SelectableRich<'a, Link, Message>
where
    Link: Clone + 'static,
    Message: 'a,
{
    SelectableRich::with_spans(spans)
}
impl<'a, Link, Message> SelectableRich<'a, Link, Message>
where
    Link: Clone + 'static,
{
    pub fn with_spans(spans: impl Into<Cow<'a, [Span<'a, Link, Font>]>>) -> Self {
        Self {
            spans: spans.into(),
            size: None,
            line_height: LineHeight::default(),
            width: Length::Shrink,
            height: Length::Shrink,
            font: None,
            color: None,
            selection_color: DEFAULT_SELECTION_COLOR,
            align_x: Alignment::Default,
            align_y: alignment::Vertical::Top,
            wrapping: Wrapping::Word,
            on_link_click: None,
        }
    }

    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.size = Some(size.into());
        self
    }

    pub fn line_height(mut self, line_height: impl Into<LineHeight>) -> Self {
        self.line_height = line_height.into();
        self
    }

    #[allow(dead_code)]
    pub fn font(mut self, font: Font) -> Self {
        self.font = Some(font);
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    #[allow(dead_code)]
    pub fn color_maybe(mut self, color: Option<Color>) -> Self {
        self.color = color;
        self
    }

    pub fn selection_color(mut self, color: Color) -> Self {
        self.selection_color = color;
        self
    }

    #[allow(dead_code)]
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    #[allow(dead_code)]
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    #[allow(dead_code)]
    pub fn align_x(mut self, align_x: impl Into<Alignment>) -> Self {
        self.align_x = align_x.into();
        self
    }

    #[allow(dead_code)]
    pub fn align_y(mut self, align_y: impl Into<alignment::Vertical>) -> Self {
        self.align_y = align_y.into();
        self
    }

    pub fn wrapping(mut self, wrapping: Wrapping) -> Self {
        self.wrapping = wrapping;
        self
    }

    pub fn on_link_click(mut self, f: impl Fn(Link) -> Message + 'a) -> Self {
        self.on_link_click = Some(Box::new(f));
        self
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct TextCursor {
    pub(super) line: usize,
    pub(super) byte: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Selection {
    pub(super) anchor: TextCursor,
    pub(super) focus: TextCursor,
}
impl Selection {
    pub(super) fn ordered(self) -> (TextCursor, TextCursor) {
        if self.anchor <= self.focus {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }

    pub(super) fn is_empty(self) -> bool {
        self.anchor == self.focus
    }
}
pub(super) struct LineEntry<Link, P: text::Paragraph> {
    pub(super) spans: Vec<Span<'static, Link, Font>>,
    pub(super) raw_text: String,
    pub(super) paragraph: P,
    pub(super) y_offset: f32,
    pub(super) height: f32,
    pub(super) sel_cache_range: Option<(usize, usize)>,
    pub(super) sel_cache_rects: Vec<Rectangle>,
}
pub(super) struct State<Link, P: text::Paragraph> {
    pub(super) source_spans: Vec<Span<'static, Link, Font>>,
    pub(super) lines: Vec<LineEntry<Link, P>>,
    pub(super) last_bounds: Size,
    pub(super) last_size: Pixels,
    pub(super) last_font: Font,
    pub(super) last_line_height: LineHeight,
    pub(super) last_wrapping: Wrapping,
    pub(super) selection: Option<Selection>,
    pub(super) dragging: bool,
    pub(super) drag_moved: bool,
    pub(super) pressed_pos: Option<Point>,
    pub(super) hovered_link: Option<(usize, usize)>,
    pub(super) pressed_link: Option<(usize, usize)>,
    pub(super) last_click_at: Option<Instant>,
    pub(super) last_click_pos: Option<Point>,
    pub(super) click_count: u8,
}
impl<Link, P: text::Paragraph> Default for State<Link, P> {
    fn default() -> Self {
        Self {
            source_spans: Vec::new(),
            lines: Vec::new(),
            last_bounds: Size::ZERO,
            last_size: Pixels(14.0),
            last_font: Font::DEFAULT,
            last_line_height: LineHeight::default(),
            last_wrapping: Wrapping::Word,
            selection: None,
            dragging: false,
            drag_moved: false,
            pressed_pos: None,
            hovered_link: None,
            pressed_link: None,
            last_click_at: None,
            last_click_pos: None,
            click_count: 0,
        }
    }
}
/// Splits a span list into logical lines on `\n`.
/// Each logical line becomes one cosmic-text buffer line so `hit_test` byte offsets align accurately.
pub(super) fn split_spans_into_lines<Link: Clone>(
    spans: &[Span<'_, Link, Font>],
) -> Vec<(Vec<Span<'static, Link, Font>>, String)> {
    let mut result: Vec<(Vec<Span<'static, Link, Font>>, String)> = Vec::new();
    let mut cur_spans: Vec<Span<'static, Link, Font>> = Vec::new();
    let mut cur_text = String::new();

    for span in spans {
        let s = span.text.as_ref();
        let mut first = true;
        for part in s.split('\n') {
            if !first {
                result.push((std::mem::take(&mut cur_spans), std::mem::take(&mut cur_text)));
            }
            first = false;
            if !part.is_empty() {
                let mut cloned = span.clone().to_static();
                cloned.text = Cow::Owned(part.to_string());
                cur_text.push_str(part);
                cur_spans.push(cloned);
            }
        }
    }
    result.push((cur_spans, cur_text));
    result
}
pub(super) fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}
pub(super) fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
pub(super) fn word_bounds_at(s: &str, byte_idx: usize) -> (usize, usize) {
    if s.is_empty() {
        return (0, 0);
    }
    let idx = clamp_char_boundary(s, byte_idx);
    let probe = if idx < s.len() {
        idx
    } else {
        s.char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
    };
    let target_is_word = s[probe..].chars().next().is_some_and(is_word_char);

    let mut start = probe;
    for (i, ch) in s[..probe].char_indices().rev() {
        if is_word_char(ch) == target_is_word {
            start = i;
        } else {
            break;
        }
    }

    let mut end = probe;
    for (i, ch) in s[probe..].char_indices() {
        if is_word_char(ch) == target_is_word {
            end = probe + i + ch.len_utf8();
        } else {
            break;
        }
    }
    (start, end)
}
pub(super) fn extract_selected_text<Link, P: text::Paragraph>(
    lines: &[LineEntry<Link, P>],
    sel: Selection,
) -> String {
    let (start, end) = sel.ordered();
    if lines.is_empty() || start == end {
        return String::new();
    }
    let last_line = lines.len() - 1;
    let s_line = start.line.min(last_line);
    let e_line = end.line.min(last_line);

    let mut out = String::new();
    for (idx, line) in lines.iter().enumerate().take(e_line + 1).skip(s_line) {
        let from = if idx == s_line {
            clamp_char_boundary(&line.raw_text, start.byte)
        } else {
            0
        };
        let to = if idx == e_line {
            clamp_char_boundary(&line.raw_text, end.byte)
        } else {
            line.raw_text.len()
        };
        if from < to {
            out.push_str(&line.raw_text[from..to]);
        }
        if idx < e_line {
            out.push('\n');
        }
    }
    out
}
