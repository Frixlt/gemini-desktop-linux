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


impl ParsedMarkdown {
    pub(crate) fn empty() -> Self {
        Self {
            blocks: Vec::new(),
            image_ref_count: 0,
            canvas_ref_count: 0,
            local_images: Vec::new(),
            local_files: Vec::new(),
        }
    }

    pub(crate) fn local_image_paths(&self) -> Vec<std::path::PathBuf> {
        self.local_images.iter().map(|img| img.path.clone()).collect()
    }

    pub(crate) fn parse(raw: &str) -> Self {
        if raw.is_empty() {
            return Self::empty();
        }

        let lines: Vec<&str> = raw.split_inclusive('\n').collect();
        let mut blocks: Vec<MarkdownBlock> = Vec::new();
        let mut rich_buf = String::with_capacity(raw.len());
        let mut in_fenced_code = false;
        let mut fence_char = '`';
        let mut fence_len = 0usize;
        let mut image_ref_count = 0usize;
        let mut canvas_ref_count = 0usize;
        let mut local_images: Vec<LocalImageRef> = Vec::new();
        let mut local_files: Vec<LocalFileRef> = Vec::new();

        let flush_rich = |buf: &mut String, out: &mut Vec<MarkdownBlock>| {
            if !buf.trim().is_empty() {
                let processed = preprocess_markdown(buf);
                out.push(MarkdownBlock::Rich(Box::new(markdown::Content::parse(
                    &processed,
                ))));
            }
            buf.clear();
        };

        let mut i = 0usize;
        while i < lines.len() {
            let line = lines[i];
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
                rich_buf.push_str(line);
                i += 1;
                continue;
            }

            if in_fenced_code {
                rich_buf.push_str(line);
                i += 1;
                continue;
            }

            // 1. Detect GFM table block (header row + separator row).
            if i + 1 < lines.len()
                && looks_like_table_row(lines[i])
                && parse_table_separator(lines[i + 1]).is_some()
            {
                let mut end = i + 2;
                while end < lines.len() && looks_like_table_row(lines[end]) {
                    end += 1;
                }
                if let Some(tbl) = parse_gfm_table(&lines[i..end]) {
                    flush_rich(&mut rich_buf, &mut blocks);
                    blocks.push(MarkdownBlock::Table(tbl));
                    i = end;
                    continue;
                }
            }

            // 1.5. Standalone LaTeX display math block (`$$...$$` or `\[...\]`, single-line or multi-line,
            // supporting optional list/blockquote prefixes and trailing punctuation).
            let math_candidate = strip_math_line_prefix(trimmed.trim_end());
            if let Some(after_open) = math_candidate.strip_prefix("$$") {
                if let Some(inner) = strip_math_close_with_punct(after_open, "$$")
                    && !after_open.is_empty()
                {
                    if !inner.trim().is_empty() {
                        flush_rich(&mut rich_buf, &mut blocks);
                        blocks.push(make_math_block(inner));
                        i += 1;
                        continue;
                    }
                } else {
                    let first_rest = after_open.trim();
                    let mut end = i + 1;
                    let mut math_body = String::new();
                    if !first_rest.is_empty() {
                        math_body.push_str(first_rest);
                    }
                    let mut closed = false;
                    while end < lines.len() {
                        let t = strip_math_line_prefix(lines[end].trim());
                        if strip_math_close_with_punct(t, "$$").is_some_and(|b| b.trim().is_empty()) {
                            closed = true;
                            break;
                        }
                        if let Some(before) = strip_math_close_with_punct(t, "$$") {
                            if !before.trim().is_empty() {
                                if !math_body.is_empty() {
                                    math_body.push('\n');
                                }
                                math_body.push_str(before.trim_end());
                            }
                            closed = true;
                            break;
                        }
                        if !math_body.is_empty() {
                            math_body.push('\n');
                        }
                        math_body.push_str(strip_math_line_prefix(lines[end].trim_start()));
                        end += 1;
                    }
                    if closed && !math_body.trim().is_empty() {
                        flush_rich(&mut rich_buf, &mut blocks);
                        blocks.push(make_math_block(&math_body));
                        i = end + 1;
                        continue;
                    }
                }
            } else if let Some(after_open) = math_candidate.strip_prefix("\\[") {
                if let Some(inner) = strip_math_close_with_punct(after_open, "\\]")
                    && !after_open.is_empty()
                {
                    if !inner.trim().is_empty() {
                        flush_rich(&mut rich_buf, &mut blocks);
                        blocks.push(make_math_block(inner));
                        i += 1;
                        continue;
                    }
                } else {
                    let first_rest = after_open.trim();
                    let mut end = i + 1;
                    let mut math_body = String::new();
                    if !first_rest.is_empty() {
                        math_body.push_str(first_rest);
                    }
                    let mut closed = false;
                    while end < lines.len() {
                        let t = strip_math_line_prefix(lines[end].trim());
                        if strip_math_close_with_punct(t, "\\]").is_some_and(|b| b.trim().is_empty()) {
                            closed = true;
                            break;
                        }
                        if let Some(before) = strip_math_close_with_punct(t, "\\]") {
                            if !before.trim().is_empty() {
                                if !math_body.is_empty() {
                                    math_body.push('\n');
                                }
                                math_body.push_str(before.trim_end());
                            }
                            closed = true;
                            break;
                        }
                        if !math_body.is_empty() {
                            math_body.push('\n');
                        }
                        math_body.push_str(strip_math_line_prefix(lines[end].trim_start()));
                        end += 1;
                    }
                    if closed && !math_body.trim().is_empty() {
                        flush_rich(&mut rich_buf, &mut blocks);
                        blocks.push(make_math_block(&math_body));
                        i = end + 1;
                        continue;
                    }
                }
            }

            // 2. Split out special googleusercontent placeholder URLs (generated images / Canvas chips).
            if contains_special_placeholder(line) {
                split_line_placeholders(
                    line,
                    &mut rich_buf,
                    &mut blocks,
                    &mut image_ref_count,
                    &mut canvas_ref_count,
                );
                i += 1;
                continue;
            }

            // 2.5. Split out inline local file:// images (`![alt](file:///...)`) and collect local file links.
            if line.contains("file://")
                && split_local_file_line(
                    line,
                    &mut rich_buf,
                    &mut blocks,
                    &mut local_images,
                    &mut local_files,
                )
            {
                i += 1;
                continue;
            }

            rich_buf.push_str(line);
            i += 1;
        }

        flush_rich(&mut rich_buf, &mut blocks);

        Self {
            blocks,
            image_ref_count,
            canvas_ref_count,
            local_images,
            local_files,
        }
    }

    /// Incrementally appends a plain-text streaming delta to the trailing `Rich` block in O(delta).
    /// Tables, code fences, bold boundaries, and special placeholders require a full reparse;
    /// when `defer_reparse == true`, defers reparsing and returns `true` (dirty) for throttling.
    pub(crate) fn push_delta(
        &mut self,
        prev_ended_star: bool,
        delta: &str,
        full_text: &str,
        defer_reparse: bool,
    ) -> bool {
        let tail_start = full_text.len().saturating_sub(96);
        let mut tail_idx = tail_start;
        while tail_idx < full_text.len() && !full_text.is_char_boundary(tail_idx) {
            tail_idx += 1;
        }
        let tail = &full_text[tail_idx..];

        let has_structural = prev_ended_star
            || delta.contains('*')
            || delta.contains('|')
            || delta.contains('<')
            || delta.contains('`')
            || delta.contains('~')
            || delta.contains('$')
            || tail.contains("googleusercontent.com/")
            || contains_br_tag_ci(tail);

        if !has_structural && !delta.is_empty() {
            if let Some(MarkdownBlock::Rich(content)) = self.blocks.last_mut() {
                content.push_str(delta);
                return false;
            }
            if self.blocks.is_empty() {
                self.blocks
                    .push(MarkdownBlock::Rich(Box::new(markdown::Content::parse(delta))));
                return false;
            }
        }
        if defer_reparse {
            return true;
        }
        *self = Self::parse(full_text);
        false
    }

    /// Returns the raw GFM table markdown for the given block index (lazy copy on click).
    pub(crate) fn table_raw_markdown(&self, block_idx: usize) -> Option<&str> {
        match self.blocks.get(block_idx)? {
            MarkdownBlock::Table(tbl) => Some(&tbl.raw_markdown),
            _ => None,
        }
    }

    /// Finds the `code_idx`-th code block source inside the given Rich block via DFS (lazy copy on click).
    pub(crate) fn code_block_text(&self, block_idx: usize, code_idx: usize) -> Option<&str> {
        let MarkdownBlock::Rich(content) = self.blocks.get(block_idx)? else {
            return None;
        };
        let mut cursor = 0usize;
        find_code_block_in_items(content.items(), code_idx, &mut cursor)
    }
}

