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


pub(crate) fn preprocess_markdown(raw: &str) -> String {
    if !raw.contains("**")
        && !contains_br_tag(raw)
        && !raw.contains('$')
        && !raw.contains("\\(")
        && !raw.contains("\\[")
        && !has_ordered_list_gt1_after_newline(raw)
    {
        return raw.to_string();
    }

    let mut out = String::with_capacity(raw.len() + 32);
    let mut in_fenced_code = false;
    let mut fence_char = '`';
    let mut fence_len = 0usize;
    let mut seen_list_item = false;
    let mut prev_nonblank = false;

    let lines: Vec<&str> = raw.split_inclusive('\n').collect();
    for line in lines {
        let trimmed = line.trim_start();
        if let Some((ch, count)) = leading_fence(trimmed) {
            if !in_fenced_code {
                in_fenced_code = true;
                fence_char = ch;
                fence_len = count;
            } else if ch == fence_char
                && count >= fence_len
                && trimmed[count..].trim().is_empty()
            {
                in_fenced_code = false;
            }
            out.push_str(line);
            prev_nonblank = true;
            continue;
        }

        if in_fenced_code {
            out.push_str(line);
            continue;
        }

        let is_blank = trimmed.trim().is_empty();
        if !is_blank {
            // CommonMark forbids an ordered list with start != 1 (e.g. `4. ...`) from
            // interrupting a paragraph. When a display-math block (`$$...$$`) splits item 3
            // from its trailing note, the next Rich block begins with that note as a plain
            // paragraph followed immediately by `4. ...`. Inserting a blank line preserves `4.`
            // as a distinct ordered list item.
            if !seen_list_item && prev_nonblank && is_ordered_list_start_gt1(line) {
                out.push('\n');
            }
            if is_list_item_line(trimmed) {
                seen_list_item = true;
            }
        }
        prev_nonblank = !is_blank;

        let math_line = crate::latex::replace_inline_latex(line);
        preprocess_inline_line(&math_line, &mut out);
    }

    out
}

fn has_ordered_list_gt1_after_newline(raw: &str) -> bool {
    raw.contains('\n') && raw.lines().skip(1).any(is_ordered_list_start_gt1)
}

fn is_ordered_list_start_gt1(line: &str) -> bool {
    let leading_spaces = line.bytes().take_while(|&b| b == b' ').count();
    if leading_spaces > 3 {
        return false;
    }
    let rest = &line[leading_spaces..];
    let digit_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len == 0 || digit_len > 9 {
        return false;
    }
    let num: u32 = match rest[..digit_len].parse() {
        Ok(n) => n,
        Err(_) => return false,
    };
    if num < 2 {
        return false;
    }
    let after = &rest[digit_len..];
    after.starts_with(". ") || after.starts_with(") ") || after.starts_with(".\t") || after.starts_with(")\t")
}

fn is_list_item_line(trimmed: &str) -> bool {
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return true;
    }
    let digit_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 && digit_len <= 9 {
        let after = &trimmed[digit_len..];
        return after.starts_with(". ") || after.starts_with(") ");
    }
    false
}

pub(super) fn leading_fence(trimmed: &str) -> Option<(char, usize)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    if count >= 3 {
        Some((first, count))
    } else {
        None
    }
}

pub(super) fn preprocess_inline_line(line: &str, out: &mut String) {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut i = 0usize;
    let mut in_code_ticks = 0usize;
    let mut bold_open = false;

    while i < len {
        // Pass inline code spans (backticks) through unchanged.
        if chars[i] == '`' {
            let mut count = 0usize;
            while i + count < len && chars[i + count] == '`' {
                out.push('`');
                count += 1;
            }
            if in_code_ticks == 0 {
                in_code_ticks = count;
            } else if in_code_ticks == count {
                in_code_ticks = 0;
            }
            i += count;
            continue;
        }

        if in_code_ticks > 0 {
            out.push(chars[i]);
            i += 1;
            continue;
        }

        // Pass escaped characters through unchanged.
        if chars[i] == '\\' && i + 1 < len {
            out.push(chars[i]);
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }

        // Convert `<br>`, `<br/>`, and `<br />` outside inline code into markdown hard line breaks.
        if chars[i] == '<'
            && let Some(tag_len) = match_br_tag_chars(&chars, i)
        {
            let next_idx = i + tag_len;
            let followed_by_newline = next_idx < len
                && (chars[next_idx] == '\n'
                    || (chars[next_idx] == '\r'
                        && next_idx + 1 < len
                        && chars[next_idx + 1] == '\n'));
            if followed_by_newline {
                out.push_str("  ");
            } else {
                out.push_str("  \n");
            }
            i += tag_len;
            continue;
        }

        // Treat only exactly two asterisks (`**`) as a bold boundary (leave `***` or more intact).
        if chars[i] == '*' && i + 1 < len && chars[i + 1] == '*' {
            let prev_is_star = i > 0 && chars[i - 1] == '*';
            let next_is_star = i + 2 < len && chars[i + 2] == '*';
            if !prev_is_star && !next_is_star {
                let prev_char = if i > 0 { Some(chars[i - 1]) } else { None };
                let next_char = if i + 2 < len {
                    Some(chars[i + 2])
                } else {
                    None
                };

                if !bold_open {
                    let can_open = next_char.is_some_and(|c| !c.is_whitespace());
                    out.push_str("**");
                    if can_open {
                        bold_open = true;
                        if prev_char.is_some_and(is_word_char)
                            && next_char.is_some_and(is_cjk_edge_punct)
                        {
                            out.push('\u{200B}');
                        }
                    }
                    i += 2;
                    continue;
                } else {
                    let can_close = prev_char.is_some_and(|c| !c.is_whitespace());
                    if can_close {
                        bold_open = false;
                        if prev_char.is_some_and(is_cjk_edge_punct)
                            && next_char.is_some_and(is_word_char)
                        {
                            out.push('\u{200B}');
                        }
                    }
                    out.push_str("**");
                    i += 2;
                    continue;
                }
            }
        }

        out.push(chars[i]);
        i += 1;
    }
}

pub(super) fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

pub(super) fn is_cjk_edge_punct(c: char) -> bool {
    matches!(
        c,
        ')' | '('
            | ']'
            | '['
            | '}'
            | '{'
            | '"'
            | '\''
            | '”'
            | '“'
            | '’'
            | '‘'
            | '>'
            | '<'
            | '»'
            | '«'
            | '」'
            | '「'
            | '』'
            | '『'
            | '》'
            | '《'
            | '〉'
            | '〈'
            | '】'
            | '【'
            | '%'
            | '.'
            | ','
            | '!'
            | '?'
            | ':'
            | ';'
            | '…'
            | '·'
            | '~'
            | '°'
            | '₩'
            | '$'
            | '€'
            | '£'
            | '¥'
    )
}

pub(super) fn mix_color(a: Color, b: Color, t: f32) -> Color {
    let k = t.clamp(0.0, 1.0);
    Color::from_rgba(
        a.r + (b.r - a.r) * k,
        a.g + (b.g - a.g) * k,
        a.b + (b.b - a.b) * k,
        a.a + (b.a - a.a) * k,
    )
}

/// Returns true if the link span is part of a parenthesized citation like `([Source](url))` or `([S1](u1), [S2](u2))`.
pub(super) fn is_parenthesized_citation_span(
    spans: &[iced::widget::text::Span<'static, markdown::Uri>],
    idx: usize,
) -> bool {
    let Some(span) = spans.get(idx) else {
        return false;
    };
    if span.link.is_none() {
        return false;
    }
    // Keep links displaying a bare URL inside parentheses (`(https://...)`) as normal links, not citation badges.
    let trimmed = span.text.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return false;
    }
    // Check whether preceding spans hit an opening `(` before any closing `)`.
    let mut found_open = false;
    for prev in spans[..idx].iter().rev() {
        if prev.link.is_some() {
            continue;
        }
        let mut hit_boundary = false;
        for ch in prev.text.chars().rev() {
            if ch == '(' {
                found_open = true;
                hit_boundary = true;
                break;
            }
            if ch == ')' || ch == '\n' {
                hit_boundary = true;
                break;
            }
            if !ch.is_whitespace() && !matches!(ch, ',' | ';' | '·' | '/') {
                hit_boundary = true;
                break;
            }
        }
        if hit_boundary {
            break;
        }
    }
    if !found_open {
        return false;
    }

    // Check whether following spans hit a closing `)` before any opening `(`.
    for next in &spans[idx + 1..] {
        if next.link.is_some() {
            continue;
        }
        for ch in next.text.chars() {
            if ch == ')' {
                return true;
            }
            if ch == '(' || ch == '\n' {
                return false;
            }
            if !ch.is_whitespace() && !matches!(ch, ',' | ';' | '·' | '/') {
                return false;
            }
        }
    }
    false
}

/// `iced::widget::text::Span::padding` expands only the background highlight box without changing layout width.
/// Clamp padding to 0 on sides flush against non-whitespace characters so shading never overlaps neighbors.
pub(super) fn inline_code_padding_for_span(
    spans: &[iced::widget::text::Span<'_, markdown::Uri>],
    idx: usize,
) -> Padding {
    let prev_char = spans[..idx]
        .iter()
        .rev()
        .find_map(|s| s.text.chars().next_back());
    let next_char = spans[idx + 1..]
        .iter()
        .find_map(|s| s.text.chars().next());

    let left = match prev_char {
        None => 1.5,
        Some(c) if c.is_whitespace() => 2.0,
        Some(_) => 0.0,
    };
    let right = match next_char {
        None => 1.5,
        Some(c) if c.is_whitespace() => 2.0,
        Some(_) => 0.0,
    };

    Padding {
        top: 0.0,
        right,
        bottom: 0.0,
        left,
    }
}
