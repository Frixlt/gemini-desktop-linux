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


pub(super) fn looks_like_table_row(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() || !t.contains('|') {
        return false;
    }
    // Skip prose starting with blockquotes, lists, or code blocks; only allow pipe tables.
    if t.starts_with('>') || t.starts_with("```") || t.starts_with("~~~") {
        return false;
    }
    split_table_cells(t).len() >= 2
}

pub(super) fn parse_table_separator(line: &str) -> Option<Vec<TableAlign>> {
    let t = line.trim();
    if !t.contains('|') || !t.contains('-') {
        return None;
    }
    let cells = split_table_cells(t);
    if cells.len() < 2 {
        return None;
    }
    let mut aligns = Vec::with_capacity(cells.len());
    for raw_cell in cells {
        let c = raw_cell.trim();
        if c.is_empty() {
            return None;
        }
        let left = c.starts_with(':');
        let right = c.ends_with(':');
        let core = c.trim_matches(':');
        if core.is_empty() || !core.chars().all(|ch| ch == '-') {
            return None;
        }
        let align = match (left, right) {
            (true, true) => TableAlign::Center,
            (false, true) => TableAlign::Right,
            _ => TableAlign::Left,
        };
        aligns.push(align);
    }
    Some(aligns)
}

/// Splits a table row into cell strings while preserving escaped pipes (`\|`) and `|` inside inline code.
pub(super) fn split_table_cells(line: &str) -> Vec<String> {
    let mut t = line.trim();
    if let Some(stripped) = t.strip_prefix('|') {
        t = stripped;
    }
    if let Some(stripped) = t.strip_suffix('|') {
        // Only strip the trailing pipe if it is not escaped as `\|`.
        if !stripped.ends_with('\\') {
            t = stripped;
        }
    }

    let chars: Vec<char> = t.chars().collect();
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut in_code = false;
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '`' {
            in_code = !in_code;
            cur.push(ch);
            i += 1;
            continue;
        }
        if ch == '\\' && i + 1 < chars.len() && chars[i + 1] == '|' {
            cur.push('|');
            i += 2;
            continue;
        }
        if ch == '|' && !in_code {
            cells.push(cur.trim().to_string());
            cur.clear();
            i += 1;
            continue;
        }
        cur.push(ch);
        i += 1;
    }
    cells.push(cur.trim().to_string());
    cells
}

/// Splits `<br>`, `<br/>`, and `<br />` tags inside cell text into lines (ignoring inline code).
pub(super) fn split_cell_br_lines(cell: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::with_capacity(cell.len());
    let bytes = cell.as_bytes();
    let mut in_code = false;
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'`' {
            in_code = !in_code;
            cur.push('`');
            i += 1;
            continue;
        }
        if !in_code
            && bytes[i] == b'<'
            && let Some(tag_len) = match_br_tag(&cell[i..])
        {
            lines.push(cur.trim().to_string());
            cur.clear();
            i += tag_len;
            continue;
        }
        let ch = cell[i..].chars().next().unwrap();
        cur.push(ch);
        i += ch.len_utf8();
    }
    lines.push(cur.trim().to_string());
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

pub(super) fn match_br_tag(s: &str) -> Option<usize> {
    if !s.starts_with('<') {
        return None;
    }
    let close = s.find('>')?;
    if close > 8 {
        return None;
    }
    let inner = s[1..close].trim().to_ascii_lowercase();
    if inner == "br" || inner == "br/" || inner == "br /" {
        Some(close + 1)
    } else {
        None
    }
}

pub(super) fn parse_cell_contents(raw_cell: &str) -> Vec<markdown::Content> {
    split_cell_br_lines(raw_cell)
        .into_iter()
        .map(|subline| {
            let processed = preprocess_markdown(&subline);
            markdown::Content::parse(&processed)
        })
        .collect()
}

/// Estimates the visual width of cell text (CJK=2, ASCII=1) to balance column widths.
pub(super) fn visual_cell_units(raw_cell: &str) -> usize {
    split_cell_br_lines(raw_cell)
        .into_iter()
        .map(|line| {
            // Measure rendered inline math rather than raw `$...$` syntax, and exclude link URLs/emphasis.
            let math_rendered = crate::latex::replace_inline_latex(&line);
            let cleaned = strip_markdown_syntax_for_width(&math_rendered);
            cleaned
                .chars()
                .map(|c| if c.is_ascii() { 1 } else { 2 })
                .sum::<usize>()
        })
        .max()
        .unwrap_or(4)
}

pub(super) fn strip_markdown_syntax_for_width(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '[' {
            // For `[label](url)`, count only the label width.
            if let Some(close_b) = chars[i + 1..].iter().position(|&c| c == ']') {
                let close_idx = i + 1 + close_b;
                if close_idx + 1 < chars.len()
                    && chars[close_idx + 1] == '('
                    && let Some(close_p) = chars[close_idx + 2..].iter().position(|&c| c == ')')
                {
                    for &c in &chars[i + 1..close_idx] {
                        out.push(c);
                    }
                    i = close_idx + 2 + close_p + 1;
                    continue;
                }
            }
        }
        if chars[i] != '*' && chars[i] != '`' {
            out.push(chars[i]);
        }
        i += 1;
    }
    out
}

pub(super) fn parse_gfm_table(table_lines: &[&str]) -> Option<ParsedTable> {
    if table_lines.len() < 2 {
        return None;
    }
    let alignments = parse_table_separator(table_lines[1])?;
    let header_raw = split_table_cells(table_lines[0]);
    if header_raw.is_empty() {
        return None;
    }

    let col_count = alignments.len().max(header_raw.len());
    let mut norm_aligns = alignments;
    while norm_aligns.len() < col_count {
        norm_aligns.push(TableAlign::Left);
    }

    let mut max_units = vec![6usize; col_count];
    let mut headers = Vec::with_capacity(col_count);
    for (col, max_u) in max_units.iter_mut().enumerate().take(col_count) {
        let raw = header_raw.get(col).map(|s| s.as_str()).unwrap_or("");
        *max_u = (*max_u).max(visual_cell_units(raw));
        headers.push(parse_cell_contents(raw));
    }

    let mut rows = Vec::with_capacity(table_lines.len().saturating_sub(2));
    for line in &table_lines[2..] {
        let raw_cells = split_table_cells(line);
        let mut parsed_row = Vec::with_capacity(col_count);
        for (col, max_u) in max_units.iter_mut().enumerate().take(col_count) {
            let raw = raw_cells.get(col).map(|s| s.as_str()).unwrap_or("");
            *max_u = (*max_u).max(visual_cell_units(raw));
            parsed_row.push(parse_cell_contents(raw));
        }
        rows.push(parsed_row);
    }

    // Balance column widths within [96px, 290px].
    let natural_widths: Vec<f32> = max_units
        .iter()
        .map(|&u| ((u as f32) * 7.8 + 28.0).clamp(96.0, 290.0))
        .collect();
    let natural_total_w: f32 = natural_widths.iter().sum();
    let needs_hscroll = col_count > 5 || natural_total_w > 820.0;
    let col_portions: Vec<u16> = natural_widths
        .iter()
        .map(|&w| (w.round() as u16).max(1))
        .collect();

    let mut col_widths = natural_widths;
    let target_min_w = 680.0;
    if natural_total_w > 0.0 && natural_total_w < target_min_w {
        let scale = target_min_w / natural_total_w;
        for w in &mut col_widths {
            *w = (*w * scale).min(360.0);
        }
    }

    let raw_markdown: String = table_lines.iter().copied().collect();
    Some(ParsedTable {
        raw_markdown: raw_markdown.trim_end().to_string(),
        alignments: norm_aligns,
        headers,
        rows,
        col_widths,
        col_portions,
        needs_hscroll,
    })
}

pub(super) fn contains_br_tag(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 4 {
        return false;
    }
    for i in 0..=bytes.len() - 3 {
        if bytes[i] == b'<'
            && bytes[i + 1].eq_ignore_ascii_case(&b'b')
            && bytes[i + 2].eq_ignore_ascii_case(&b'r')
        {
            return true;
        }
    }
    false
}

/// Returns the char length to consume if `chars[start..]` starts with a case-insensitive `<br>` tag.
pub(super) fn match_br_tag_chars(chars: &[char], start: usize) -> Option<usize> {
    let len = chars.len();
    if start + 3 >= len || chars[start] != '<' {
        return None;
    }
    if !chars[start + 1].eq_ignore_ascii_case(&'b') || !chars[start + 2].eq_ignore_ascii_case(&'r')
    {
        return None;
    }
    let mut j = start + 3;
    while j < len && chars[j].is_ascii_whitespace() {
        j += 1;
    }
    if j < len && chars[j] == '/' {
        j += 1;
        while j < len && chars[j].is_ascii_whitespace() {
            j += 1;
        }
    }
    if j < len && chars[j] == '>' {
        Some(j - start + 1)
    } else {
        None
    }
}
