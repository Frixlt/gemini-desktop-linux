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



impl<Link, Message> SelectableRich<'_, Link, Message>
where
    Link: Clone + 'static,
{
    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree
            .state
            .downcast_mut::<State<Link, <Renderer as text::Renderer>::Paragraph>>();
        let bounds = layout.bounds();

        // Update link hover state
        if self.on_link_click.is_some() {
            let prev_hovered = state.hovered_link;
            if let Some(rel) = cursor.position_in(bounds) {
                let mut found = None;
                for (li, line) in state.lines.iter().enumerate() {
                    if rel.y >= line.y_offset && rel.y < line.y_offset + line.height {
                        let local = Point::new(rel.x, rel.y - line.y_offset);
                        if let Some(si) = line.paragraph.hit_span(local)
                            && line.spans.get(si).and_then(|s| s.link.as_ref()).is_some()
                        {
                            found = Some((li, si));
                        }
                        break;
                    }
                }
                state.hovered_link = found;
            } else {
                state.hovered_link = None;
            }
            if prev_hovered != state.hovered_link {
                shell.request_redraw();
            }
        }

        let mut selection_changed = false;

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(rel) = cursor.position_in(bounds) {
                    let now = Instant::now();
                    let same_spot = state.last_click_pos.is_some_and(|p| {
                        let dx = p.x - rel.x;
                        let dy = p.y - rel.y;
                        dx * dx + dy * dy <= MULTI_CLICK_DISTANCE_SQ
                    });
                    let within_time = state
                        .last_click_at
                        .is_some_and(|t| now.duration_since(t) <= MULTI_CLICK_INTERVAL);
                    if same_spot && within_time {
                        state.click_count = (state.click_count % 3) + 1;
                    } else {
                        state.click_count = 1;
                    }
                    state.last_click_at = Some(now);
                    state.last_click_pos = Some(rel);
                    state.pressed_pos = Some(rel);
                    state.pressed_link = state.hovered_link;
                    state.drag_moved = false;

                    if let Some(cur) = hit_cursor_in_lines(&state.lines, rel) {
                        match state.click_count {
                            2 => {
                                // Double click: select word
                                CROSS_DRAG.with(|d| {
                                    let mut d = d.borrow_mut();
                                    d.active = false;
                                    d.moved = false;
                                });
                                if let Some(line) = state.lines.get(cur.line) {
                                    let (ws, we) = word_bounds_at(&line.raw_text, cur.byte);
                                    state.selection = Some(Selection {
                                        anchor: TextCursor {
                                            line: cur.line,
                                            byte: ws,
                                        },
                                        focus: TextCursor {
                                            line: cur.line,
                                            byte: we,
                                        },
                                    });
                                    state.dragging = false;
                                    selection_changed = true;
                                }
                            }
                            3 => {
                                // Triple click: select entire block
                                CROSS_DRAG.with(|d| {
                                    let mut d = d.borrow_mut();
                                    d.active = false;
                                    d.moved = false;
                                });
                                let last_line = state.lines.len().saturating_sub(1);
                                let last_len = state
                                    .lines
                                    .get(last_line)
                                    .map(|l| l.raw_text.len())
                                    .unwrap_or(0);
                                state.selection = Some(Selection {
                                    anchor: TextCursor { line: 0, byte: 0 },
                                    focus: TextCursor {
                                        line: last_line,
                                        byte: last_len,
                                    },
                                });
                                state.dragging = false;
                                selection_changed = true;
                            }
                            _ => {
                                state.selection = Some(Selection {
                                    anchor: cur,
                                    focus: cur,
                                });
                                state.dragging = true;
                                selection_changed = true;
                                if let Some(win_pos) = cursor.position() {
                                    CROSS_DRAG.with(|d| {
                                        let mut d = d.borrow_mut();
                                        d.active = true;
                                        d.moved = false;
                                        d.anchor = win_pos;
                                        d.focus = win_pos;
                                    });
                                }
                            }
                        }
                    }
                } else if state.selection.is_some() {
                    // Clicking outside the widget clears existing selection
                    state.selection = None;
                    state.dragging = false;
                    selection_changed = true;
                    clear_selection_snapshot();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(pos) = cursor.position() {
                    let cross = CROSS_DRAG.with(|d| {
                        let mut d = d.borrow_mut();
                        if !d.active {
                            return None;
                        }
                        d.focus = pos;
                        let dx = pos.x - d.anchor.x;
                        let dy = pos.y - d.anchor.y;
                        if dx * dx + dy * dy > 9.0 {
                            d.moved = true;
                        }
                        Some((d.anchor, d.focus, d.moved))
                    });

                    if let Some((anchor_win, focus_win, moved)) = cross {
                        if moved {
                            state.drag_moved = true;
                        }
                        if !moved {
                            // While still within drag threshold, only update the cursor in the origin widget
                            if state.dragging {
                                let rel = Point::new(pos.x - bounds.x, pos.y - bounds.y);
                                if let Some(cur) = hit_cursor_in_lines(&state.lines, rel)
                                    && let Some(sel) = &mut state.selection
                                    && sel.focus != cur
                                {
                                    sel.focus = cur;
                                    selection_changed = true;
                                }
                            }
                        } else if !state.lines.is_empty() {
                            let (top, bot) = if anchor_win.y < focus_win.y
                                || ((anchor_win.y - focus_win.y).abs() < 0.5
                                    && anchor_win.x <= focus_win.x)
                            {
                                (anchor_win, focus_win)
                            } else {
                                (focus_win, anchor_win)
                            };

                            let new_sel = if bot.y <= bounds.y || top.y >= bounds.y + bounds.height
                            {
                                None
                            } else {
                                let last_line = state.lines.len().saturating_sub(1);
                                let last_len = state
                                    .lines
                                    .get(last_line)
                                    .map(|l| l.raw_text.len())
                                    .unwrap_or(0);
                                let start_cur = if top.y <= bounds.y {
                                    Some(TextCursor { line: 0, byte: 0 })
                                } else {
                                    hit_cursor_in_lines(
                                        &state.lines,
                                        Point::new(top.x - bounds.x, top.y - bounds.y),
                                    )
                                };
                                let end_cur = if bot.y >= bounds.y + bounds.height {
                                    Some(TextCursor {
                                        line: last_line,
                                        byte: last_len,
                                    })
                                } else {
                                    hit_cursor_in_lines(
                                        &state.lines,
                                        Point::new(bot.x - bounds.x, bot.y - bounds.y),
                                    )
                                };
                                match (start_cur, end_cur) {
                                    (Some(a), Some(b)) => Some(Selection {
                                        anchor: a,
                                        focus: b,
                                    }),
                                    _ => None,
                                }
                            };

                            if state.selection != new_sel {
                                state.selection = new_sel;
                                selection_changed = true;
                            }
                        }
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let was_dragging = state.dragging;
                let moved = state.drag_moved
                    || CROSS_DRAG.with(|d| {
                        let mut d = d.borrow_mut();
                        let m = d.moved;
                        d.active = false;
                        m
                    });
                state.dragging = false;
                state.pressed_pos = None;

                if let Some(sel) = state.selection
                    && !sel.is_empty()
                {
                    let text = extract_selected_text(&state.lines, sel);
                    if !text.is_empty() {
                        let release_pos = cursor.position();
                        let combined = CROSS_DRAG.with(|d| {
                            let d = &mut *d.borrow_mut();
                            let out = push_combined_selection(
                                &mut d.last_primary_at,
                                &mut d.primary_parts,
                                bounds,
                                text,
                            );
                            let anchor = release_pos.unwrap_or(d.focus);
                            store_selection_snapshot(d, out.clone(), anchor);
                            out
                        });
                        clipboard.write(ClipboardKind::Primary, combined);
                    }
                } else if !moved
                    && let (Some(on_click), Some(pressed)) = (&self.on_link_click, state.pressed_link)
                    && Some(pressed) == state.hovered_link
                    && let Some(link) = state
                        .lines
                        .get(pressed.0)
                        .and_then(|l| l.spans.get(pressed.1))
                        .and_then(|s| s.link.clone())
                {
                    shell.publish(on_click(link));
                }

                if was_dragging && !moved && state.selection.is_some_and(Selection::is_empty) {
                    state.selection = None;
                    selection_changed = true;
                    clear_selection_snapshot();
                }
                state.pressed_link = None;
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                ..
            }) => {
                if let Some(sel) = state.selection
                    && !sel.is_empty()
                    && modifiers.command()
                    && !modifiers.alt()
                    && key.to_latin(*physical_key) == Some('c')
                {
                    let selected = extract_selected_text(&state.lines, sel);
                    if !selected.is_empty() {
                        let combined = CROSS_DRAG.with(|d| {
                            let d = &mut *d.borrow_mut();
                            push_combined_selection(
                                &mut d.last_copy_at,
                                &mut d.copy_parts,
                                bounds,
                                selected,
                            )
                        });
                        clipboard.write(ClipboardKind::Standard, combined);
                    }
                } else if matches!(key, Key::Named(keyboard::key::Named::Escape))
                    && state.selection.is_some()
                {
                    CROSS_DRAG.with(|d| {
                        let mut d = d.borrow_mut();
                        d.active = false;
                        d.moved = false;
                        d.selection_snapshot = None;
                    });
                    state.selection = None;
                    selection_changed = true;
                }
            }
            _ => {}
        }

        if selection_changed {
            // Refresh highlight rectangle cache only for changed selection ranges.
            let sel_ordered = state
                .selection
                .filter(|s| !s.is_empty())
                .map(Selection::ordered);
            let bounds_for_sel = state.last_bounds;
            let size = state.last_size;
            let font = state.last_font;
            let line_height = state.last_line_height;
            let wrapping = state.last_wrapping;
            for (li, line) in state.lines.iter_mut().enumerate() {
                if let Some((start, end)) = sel_ordered
                    && li >= start.line
                    && li <= end.line
                {
                    let from = if li == start.line { start.byte } else { 0 };
                    let to = if li == end.line {
                        end.byte
                    } else {
                        line.raw_text.len()
                    };
                    let _ = compute_line_selection_rects(
                        line,
                        from,
                        to,
                        bounds_for_sel,
                        size,
                        font,
                        line_height,
                        self.align_x,
                        self.align_y,
                        wrapping,
                    );
                } else {
                    line.sel_cache_range = None;
                    line.sel_cache_rects.clear();
                }
            }
            shell.request_redraw();
        }
    }

}
