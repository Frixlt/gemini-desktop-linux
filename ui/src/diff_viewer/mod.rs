#![allow(unused_imports)]
mod word_diff;

use std::collections::HashMap;

use iced::widget::{button, column, container, rich_text, row, scrollable, space, span, text};
use iced::{Alignment, Background, Border, Color, Element, Fill, Font, Length};

use crate::i18n::{Locale, t};
use crate::ipc_inspector::FileDiffEntry;
use crate::theme::{AppTheme, font_medium};
use crate::{Message, ghost_btn_style};


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;

#[cfg(test)]
pub(crate) use word_diff::compute_word_diff;
use word_diff::compute_hunk_word_highlights_cached;
/// Default visible lines per file before showing the `Show +N more lines` pagination bar.
/// Keeps even 500,000-line diffs rendering in < 1ms per frame.
pub(crate) const DEFAULT_DIFF_PAGE_LINES: usize = 250;
pub(crate) const REVIEW_ALL_INITIAL_LINES: usize = 120;
/// Format a file path into breadcrumb segments (e.g. `["…", "ui", "src", "main.rs"]`).
pub(crate) fn path_breadcrumbs(path: &str) -> Vec<String> {
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() <= 4 {
        parts.into_iter().map(String::from).collect()
    } else {
        let mut out = vec!["…".to_string()];
        for seg in &parts[parts.len() - 4..] {
            out.push((*seg).to_string());
        }
        out
    }
}
/// Counts total diff lines across all hunks (used for huge-file pagination indicator).
pub(crate) fn total_hunk_lines(entry: &FileDiffEntry) -> usize {
    entry.hunks.iter().map(|h| h.lines.len()).sum()
}
/// Render a single file's diff (breadcrumbs, +/- badge, hunks, gaps, and pagination) inside a scrollable.
pub(crate) fn view_file_diff<'a>(
    entry: &'a FileDiffEntry,
    expanded_gaps: &HashMap<(String, usize), usize>,
    line_limit: usize,
    pal: &AppTheme,
    loc: Locale,
) -> Element<'a, Message> {
    let header = render_file_header(entry, pal);
    let diff_rows = build_file_diff_rows(entry, expanded_gaps, line_limit, pal, loc);
    let scroll_fg = pal.text_primary;
    let body_scroll = scrollable(diff_rows)
        .height(Fill)
        .width(Fill)
        .direction(scrollable::Direction::Both {
            vertical: scrollable::Scrollbar::default().width(5).scroller_width(5),
            horizontal: scrollable::Scrollbar::default().width(5).scroller_width(5),
        })
        .style(move |_, status| AppTheme::subtle_scrollable_style_with_fg(scroll_fg, status));

    column![header, body_scroll]
        .spacing(8)
        .width(Fill)
        .height(Fill)
        .into()
}
/// Render a single file's header + paginated diff rows without an outer scrollable (for Review All mode).
pub(crate) fn view_file_diff_inline<'a>(
    entry: &'a FileDiffEntry,
    expanded_gaps: &HashMap<(String, usize), usize>,
    line_limit: usize,
    pal: &AppTheme,
    loc: Locale,
) -> Element<'a, Message> {
    let header = render_file_header(entry, pal);
    let diff_rows = build_file_diff_rows(entry, expanded_gaps, line_limit, pal, loc);
    let scroll_fg = pal.text_primary;
    let h_scroll = scrollable(diff_rows)
        .width(Fill)
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::default().width(5).scroller_width(5),
        ))
        .style(move |_, status| AppTheme::subtle_scrollable_style_with_fg(scroll_fg, status));

    column![header, h_scroll].spacing(4).width(Fill).into()
}
pub(super) fn render_file_header<'a>(entry: &'a FileDiffEntry, pal: &AppTheme) -> Element<'a, Message> {
    let is_dark = pal.is_dark;
    let text_primary = pal.text_primary;
    let text_muted = pal.text_muted;
    let border_subtle = pal.border_subtle;
    let bg_composer = pal.bg_composer;
    let add_fg = if is_dark {
        Color::from_rgb(0.46, 0.88, 0.58)
    } else {
        Color::from_rgb(0.10, 0.50, 0.22)
    };
    let del_fg = if is_dark {
        Color::from_rgb(0.96, 0.48, 0.48)
    } else {
        Color::from_rgb(0.72, 0.14, 0.16)
    };

    let crumbs = path_breadcrumbs(&entry.path);
    let mut crumb_row = row![].spacing(4).align_y(Alignment::Center);
    let last_idx = crumbs.len().saturating_sub(1);
    for (idx, seg) in crumbs.into_iter().enumerate() {
        if idx > 0 {
            crumb_row = crumb_row.push(text("/").size(11.5).color(text_muted));
        }
        let is_last = idx == last_idx;
        crumb_row = crumb_row.push(
            text(seg)
                .size(12.0)
                .font(if is_last {
                    font_medium()
                } else {
                    Font::DEFAULT
                })
                .color(if is_last { text_primary } else { text_muted }),
        );
    }

    container(
        row![
            crumb_row,
            space::horizontal(),
            text(format!("+{}", entry.added))
                .size(11.5)
                .font(font_medium())
                .color(add_fg),
            text(format!("-{}", entry.removed))
                .size(11.5)
                .font(font_medium())
                .color(del_fg),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding([6, 10])
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(bg_composer)),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: border_subtle,
        },
        ..container::Style::default()
    })
    .into()
}
pub(super) fn build_file_diff_rows<'a>(
    entry: &'a FileDiffEntry,
    expanded_gaps: &HashMap<(String, usize), usize>,
    line_limit: usize,
    pal: &AppTheme,
    loc: Locale,
) -> iced::widget::Column<'a, Message> {
    let is_dark = pal.is_dark;
    let text_primary = pal.text_primary;
    let text_secondary = pal.text_secondary;
    let text_muted = pal.text_muted;

    let add_bg = if is_dark {
        Color::from_rgba(0.10, 0.32, 0.18, 0.42)
    } else {
        Color::from_rgba(0.78, 0.96, 0.82, 0.72)
    };
    let add_word_bg = if is_dark {
        Color::from_rgba(0.18, 0.56, 0.30, 0.58)
    } else {
        Color::from_rgba(0.55, 0.88, 0.64, 0.85)
    };
    let del_bg = if is_dark {
        Color::from_rgba(0.38, 0.12, 0.14, 0.45)
    } else {
        Color::from_rgba(0.99, 0.82, 0.84, 0.76)
    };
    let del_word_bg = if is_dark {
        Color::from_rgba(0.64, 0.18, 0.22, 0.60)
    } else {
        Color::from_rgba(0.95, 0.60, 0.64, 0.86)
    };

    let mut diff_rows = column![].spacing(0).width(Length::Shrink);
    let max_lines = line_limit.max(50);
    let mut rendered_lines: usize = 0;
    let total_lines = total_hunk_lines(entry);

    if entry.hunks.is_empty() {
        diff_rows = diff_rows.push(
            container(
                text(t(loc, "No textual diff available"))
                    .size(12.0)
                    .color(text_muted),
            )
            .padding([12, 10]),
        );
        return diff_rows;
    }

    let mut prev_new_end: usize = 0;
    let mut truncated = false;

    for (hunk_idx, hunk) in entry.hunks.iter().enumerate() {
        if rendered_lines >= max_lines {
            truncated = true;
            break;
        }
        let gap_start = prev_new_end + 1;
        let gap_end = hunk.new_start.saturating_sub(1);
        if gap_end >= gap_start {
            let total_gap = gap_end - gap_start + 1;
            let revealed = expanded_gaps
                .get(&(entry.path.clone(), hunk_idx))
                .copied()
                .unwrap_or(0)
                .min(total_gap);
            let remaining = total_gap.saturating_sub(revealed);
            if remaining > 0 {
                diff_rows = diff_rows.push(render_gap_bar(
                    &entry.path,
                    hunk_idx,
                    remaining,
                    pal,
                    loc,
                ));
            }
            if revealed > 0 {
                let show_start = gap_end + 1 - revealed;
                for line_no in show_start..=gap_end {
                    if rendered_lines >= max_lines {
                        truncated = true;
                        break;
                    }
                    let line_txt = entry
                        .full_lines
                        .get(line_no.saturating_sub(1))
                        .map(String::as_str)
                        .unwrap_or("");
                    diff_rows = diff_rows.push(render_plain_line(
                        None,
                        Some(line_no),
                        ' ',
                        line_txt,
                        text_muted,
                        text_secondary,
                        None,
                    ));
                    rendered_lines += 1;
                }
            }
        }

        let word_highlights =
            compute_hunk_word_highlights_cached(&entry.path, hunk_idx, &hunk.lines);

        for (li, dl) in hunk.lines.iter().enumerate() {
            if rendered_lines >= max_lines {
                truncated = true;
                break;
            }
            let (row_bg, word_bg, marker) = match dl.kind.as_str() {
                "add" => (Some(add_bg), add_word_bg, '+'),
                "del" => (Some(del_bg), del_word_bg, '-'),
                _ => (None, Color::TRANSPARENT, ' '),
            };
            let old_no = (dl.old_line > 0).then_some(dl.old_line);
            let new_no = (dl.new_line > 0).then_some(dl.new_line);

            if let Some(spans) = word_highlights.get(li).and_then(|o| o.as_ref()) {
                let mut rt_spans = Vec::with_capacity(spans.len());
                for sp in spans {
                    let mut s: iced::widget::text::Span<'_, ()> = span(sp.text.clone())
                        .font(Font::MONOSPACE)
                        .size(12.0)
                        .color(text_primary);
                    if sp.emphasized {
                        s = s.background(word_bg);
                    }
                    rt_spans.push(s);
                }
                let line_row = row![
                    line_num_cell(old_no, text_muted),
                    line_num_cell(new_no, text_muted),
                    text(marker.to_string())
                        .font(Font::MONOSPACE)
                        .size(12.0)
                        .color(text_primary)
                        .width(Length::Fixed(14.0)),
                    rich_text(rt_spans)
                        .wrapping(text::Wrapping::None)
                        .width(Length::Shrink),
                ]
                .spacing(6)
                .align_y(Alignment::Start)
                .width(Length::Shrink);

                diff_rows = diff_rows.push(
                    container(line_row)
                        .padding([1, 8])
                        .width(Length::Shrink)
                        .style(move |_| container::Style {
                            background: row_bg.map(Background::Color),
                            ..container::Style::default()
                        }),
                );
            } else {
                diff_rows = diff_rows.push(render_plain_line(
                    old_no,
                    new_no,
                    marker,
                    &dl.text,
                    text_muted,
                    if dl.kind == "context" {
                        text_secondary
                    } else {
                        text_primary
                    },
                    row_bg,
                ));
            }
            rendered_lines += 1;
        }

        prev_new_end = if hunk.new_count > 0 {
            hunk.new_start + hunk.new_count - 1
        } else {
            hunk.new_start
        };
    }

    if !truncated && entry.full_lines.len() > prev_new_end {
        let tail_gap_idx = entry.hunks.len();
        let gap_start = prev_new_end + 1;
        let total_gap = entry.full_lines.len() - prev_new_end;
        let revealed = expanded_gaps
            .get(&(entry.path.clone(), tail_gap_idx))
            .copied()
            .unwrap_or(0)
            .min(total_gap);
        for line_no in gap_start..(gap_start + revealed) {
            if rendered_lines >= max_lines {
                truncated = true;
                break;
            }
            let line_txt = entry
                .full_lines
                .get(line_no.saturating_sub(1))
                .map(String::as_str)
                .unwrap_or("");
            diff_rows = diff_rows.push(render_plain_line(
                None,
                Some(line_no),
                ' ',
                line_txt,
                text_muted,
                text_secondary,
                None,
            ));
            rendered_lines += 1;
        }
        let remaining = total_gap.saturating_sub(revealed);
        if remaining > 0 && !truncated {
            diff_rows = diff_rows.push(render_gap_bar(
                &entry.path,
                tail_gap_idx,
                remaining,
                pal,
                loc,
            ));
        }
    }

    if truncated {
        let remaining_diff = total_lines.saturating_sub(rendered_lines);
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let path_owned = entry.path.clone();
        let more_bar = container(
            row![
                text(format!(
                    "{rendered_lines} / {total_lines} · +{remaining_diff} {}",
                    t(loc, "more lines")
                ))
                .size(11.5)
                .color(text_muted),
                space::horizontal(),
                button(
                    text(format!("+{DEFAULT_DIFF_PAGE_LINES}"))
                        .size(11.5)
                        .font(font_medium())
                        .color(text_primary),
                )
                .on_press(Message::ShowMoreDiffLines(
                    path_owned.clone(),
                    DEFAULT_DIFF_PAGE_LINES,
                ))
                .padding([3, 10])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 6.0)),
                button(
                    text("+1000")
                        .size(11.5)
                        .font(font_medium())
                        .color(text_secondary),
                )
                .on_press(Message::ShowMoreDiffLines(path_owned, 1000))
                .padding([3, 8])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 6.0)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Fill),
        )
        .padding([6, 10])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_chip)),
            border: Border {
                width: 1.0,
                color: border_subtle,
                ..Border::default()
            },
            ..container::Style::default()
        });
        diff_rows = diff_rows.push(more_bar);
    }

    diff_rows
}
pub(super) fn line_num_cell<'a>(num: Option<usize>, color: Color) -> Element<'a, Message> {
    let s = num
        .map(|n| format!("{n:>5}"))
        .unwrap_or_else(|| "     ".to_string());
    text(s)
        .font(Font::MONOSPACE)
        .size(11.5)
        .color(color)
        .width(Length::Fixed(42.0))
        .into()
}
