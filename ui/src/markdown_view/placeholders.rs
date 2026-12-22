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


pub(super) fn find_code_block_in_items<'a>(
    items: &'a [markdown::Item],
    target: usize,
    cursor: &mut usize,
) -> Option<&'a str> {
    for item in items {
        match item {
            markdown::Item::CodeBlock { code, .. } => {
                if *cursor == target {
                    return Some(code.as_str());
                }
                *cursor += 1;
            }
            markdown::Item::List { bullets, .. } => {
                for bullet in bullets {
                    let sub = match bullet {
                        markdown::Bullet::Point { items }
                        | markdown::Bullet::Task { items, .. } => items.as_slice(),
                    };
                    if let Some(found) = find_code_block_in_items(sub, target, cursor) {
                        return Some(found);
                    }
                }
            }
            markdown::Item::Quote(contents) => {
                if let Some(found) = find_code_block_in_items(contents, target, cursor) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

pub(super) fn contains_special_placeholder(line: &str) -> bool {
    line.contains("googleusercontent.com/image_generation_content/")
        || line.contains("googleusercontent.com/immersive_entry_chip/")
}

pub(super) fn split_line_placeholders(
    line: &str,
    rich_buf: &mut String,
    blocks: &mut Vec<MarkdownBlock>,
    image_ref_count: &mut usize,
    canvas_ref_count: &mut usize,
) {
    let mut rest = line;
    while !rest.is_empty() {
        let next_img = find_placeholder_span(rest, "image_generation_content/");
        let next_canvas = find_placeholder_span(rest, "immersive_entry_chip/");

        let chosen = match (next_img, next_canvas) {
            (Some(a), Some(b)) => {
                if a.0 <= b.0 {
                    Some((a.0, a.1, true))
                } else {
                    Some((b.0, b.1, false))
                }
            }
            (Some(a), None) => Some((a.0, a.1, true)),
            (None, Some(b)) => Some((b.0, b.1, false)),
            (None, None) => None,
        };

        let Some((start, end, is_image)) = chosen else {
            rich_buf.push_str(rest);
            break;
        };

        let before = &rest[..start];
        if !before.trim().is_empty() {
            rich_buf.push_str(before);
        }
        if !rich_buf.trim().is_empty() {
            let processed = preprocess_markdown(rich_buf);
            blocks.push(MarkdownBlock::Rich(Box::new(markdown::Content::parse(
                &processed,
            ))));
        }
        rich_buf.clear();

        if is_image {
            blocks.push(MarkdownBlock::GeneratedImageRef(*image_ref_count));
            *image_ref_count += 1;
        } else {
            blocks.push(MarkdownBlock::CanvasRef(*canvas_ref_count));
            *canvas_ref_count += 1;
        }
        rest = &rest[end..];
    }
}

/// Extracts `![alt](file:///...)` and `[label](file:///...)` local file references from a line.
/// Returns `true` if inline image syntax (`![...](file:///...)`) was split into a block.
pub(super) fn split_local_file_line(
    line: &str,
    rich_buf: &mut String,
    blocks: &mut Vec<MarkdownBlock>,
    local_images: &mut Vec<LocalImageRef>,
    local_files: &mut Vec<LocalFileRef>,
) -> bool {
    let bytes = line.as_bytes();
    let mut cursor = 0usize;
    let mut split_any = false;

    while cursor < bytes.len() {
        // Find next `[`.
        let Some(rel_open) = line[cursor..].find('[') else {
            break;
        };
        let open_bracket = cursor + rel_open;
        let is_bang = open_bracket > 0 && bytes[open_bracket - 1] == b'!';
        let token_start = if is_bang { open_bracket - 1 } else { open_bracket };

        let Some(rel_close) = line[open_bracket + 1..].find("](") else {
            cursor = open_bracket + 1;
            continue;
        };
        let close_bracket = open_bracket + 1 + rel_close;
        let url_start = close_bracket + 2;
        let Some(rel_paren) = line[url_start..].find(')') else {
            cursor = url_start;
            continue;
        };
        let close_paren = url_start + rel_paren;

        let raw_label = line[open_bracket + 1..close_bracket].trim();
        let raw_url = line[url_start..close_paren].trim();
        let clean_url = raw_url.trim_matches(|c| c == '<' || c == '>');

        if clean_url.starts_with("file://")
            && let Some(path) = crate::filepicker::file_uri_to_path(clean_url)
            && is_safe_local_preview_path(&path)
        {
            let clean_label = raw_label.trim_matches('`').trim();
            let fallback_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(clean_label)
                .to_string();
            let label = if clean_label.is_empty() {
                fallback_name
            } else {
                clean_label.to_string()
            };

            if crate::capture::is_image_file(&path) {
                if is_bang {
                    let before = &line[cursor..token_start];
                    if !before.trim().is_empty() {
                        rich_buf.push_str(before);
                    }
                    if !rich_buf.trim().is_empty() {
                        let processed = preprocess_markdown(rich_buf);
                        blocks.push(MarkdownBlock::Rich(Box::new(markdown::Content::parse(
                            &processed,
                        ))));
                    }
                    rich_buf.clear();

                    let idx = if let Some(pos) = local_images.iter().position(|x| x.path == path) {
                        local_images[pos].rendered_inline = true;
                        pos
                    } else {
                        let idx = local_images.len();
                        local_images.push(LocalImageRef {
                            alt: label,
                            path,
                            uri: clean_url.to_string(),
                            rendered_inline: true,
                        });
                        idx
                    };
                    blocks.push(MarkdownBlock::LocalImage(idx));
                    split_any = true;
                    cursor = close_paren + 1;
                    continue;
                } else if !local_images.iter().any(|x| x.path == path) {
                    local_images.push(LocalImageRef {
                        alt: label,
                        path,
                        uri: clean_url.to_string(),
                        rendered_inline: false,
                    });
                }
            } else if !local_files.iter().any(|x| x.path == path) {
                local_files.push(LocalFileRef {
                    label,
                    path,
                });
            }
        }

        if split_any {
            rich_buf.push_str(&line[cursor..close_paren + 1]);
        }
        cursor = close_paren + 1;
    }

    if split_any {
        if cursor < line.len() {
            rich_buf.push_str(&line[cursor..]);
        }
        true
    } else {
        false
    }
}

/// Finds the byte range `(start, end)` of a special placeholder written as markdown image syntax
/// (`![alt](http://googleusercontent.com/...)`) or a bare URL.
pub(super) fn find_placeholder_span(s: &str, kind_path: &str) -> Option<(usize, usize)> {
    let needle = format!("googleusercontent.com/{kind_path}");
    let pos = s.find(&needle)?;

    // Scan backward for the start of http:// or https://.
    let prefix = &s[..pos];
    let url_start = if prefix.ends_with("https://") {
        pos - "https://".len()
    } else if prefix.ends_with("http://") {
        pos - "http://".len()
    } else {
        return None;
    };

    // Scan forward for the end of the URL (before whitespace, `)`, `>`, or newline).
    let tail_start = pos + needle.len();
    let mut url_end = tail_start;
    for (off, ch) in s[tail_start..].char_indices() {
        if ch.is_whitespace() || matches!(ch, ')' | ']' | '>' | '"' | '\'') {
            url_end = tail_start + off;
            break;
        }
        url_end = tail_start + off + ch.len_utf8();
    }

    // Replace the whole markdown token if wrapped in `![...](url)` or `[...](url)`.
    let mut span_start = url_start;
    let mut span_end = url_end;
    if url_start > 0
        && s.as_bytes()[url_start - 1] == b'('
        && let Some(open_bracket) = s[..url_start - 1].rfind('[')
        && s[open_bracket..url_start - 1].ends_with(']')
    {
        span_start = if open_bracket > 0 && s.as_bytes()[open_bracket - 1] == b'!' {
            open_bracket - 1
        } else {
            open_bracket
        };
        if span_end < s.len() && s.as_bytes()[span_end] == b')' {
            span_end += 1;
        }
    }

    Some((span_start, span_end))
}

