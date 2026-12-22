#![allow(unused_imports)]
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


mod parsed;
#[allow(unused_imports)]
pub(crate) use parsed::*;
mod placeholders;
#[allow(unused_imports)]
pub(crate) use placeholders::*;
mod tables;
#[allow(unused_imports)]
pub(crate) use tables::*;
mod preprocess;
#[allow(unused_imports)]
pub(crate) use preprocess::*;
mod render;
#[allow(unused_imports)]
pub(crate) use render::*;
mod viewer_1;
#[allow(unused_imports)]
pub(crate) use viewer_1::*;
mod viewer_2;
#[allow(unused_imports)]
pub(crate) use viewer_2::*;
mod viewer_3;
#[allow(unused_imports)]
pub(crate) use viewer_3::*;
mod viewer_4;
#[allow(unused_imports)]
pub(crate) use viewer_4::*;
mod viewer_5;
#[allow(unused_imports)]
pub(crate) use viewer_5::*;
mod viewer_6;
#[allow(unused_imports)]
pub(crate) use viewer_6::*;
#[cfg(test)]
mod tests;

pub(super) const BODY_LINE_HEIGHT: f32 = 1.68;
pub(super) const HEADING_LINE_HEIGHT: f32 = 1.38;
pub(super) const CODE_LINE_HEIGHT: f32 = 1.52;

/// Remaps dark-only syntax highlighting (Base16 Ocean) token colors for light code surfaces.
///
/// Known tokens map to the same Google 700-series palette used in official Gemini code blocks,
/// while other bright colors keep their hue at a readable luminance.
pub(super) fn light_code_token_color(c: Color, text_code: Color) -> Color {
    let rgb = |v: u32| {
        Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8)
    };
    let key = ((c.r * 255.0).round() as u32) << 16
        | ((c.g * 255.0).round() as u32) << 8
        | (c.b * 255.0).round() as u32;
    match key {
        0xbf616a => return rgb(0xc5221f), // variables, tags, deleted lines
        0xd08770 => return rgb(0xb55908), // numbers, constants
        0xebcb8b => return rgb(0x9a5b00), // types, classes
        0xa3be8c => return rgb(0x188038), // strings, added lines
        0x96b5b4 => return rgb(0x007b83), // builtins, escapes
        0x8fa1b3 => return rgb(0x1967d2), // functions
        0xb48ead => return rgb(0x8430ce), // keywords
        0xab7967 => return rgb(0x795548),
        0x65737e => return rgb(0x5f6368), // comments
        0xc0c5ce | 0xa7adba | 0xdfe1e8 | 0xeff1f5 => return text_code,
        _ => {}
    }

    let lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    if lum <= 0.40 {
        return c;
    }
    let chroma = c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
    if chroma < 0.09 {
        return text_code;
    }
    // Boost saturation and lower luminance to ~0.30 so it stays crisp on light surfaces.
    let boost = |ch: f32| (lum + (ch - lum) * 1.55).clamp(0.0, 1.0);
    let (r, g, b) = (boost(c.r), boost(c.g), boost(c.b));
    let scale = 0.30 / (0.2126 * r + 0.7152 * g + 0.0722 * b).max(0.30);
    Color::from_rgba(r * scale, g * scale, b * scale, c.a)
}
pub(super) const TABLE_CELL_LINE_HEIGHT: f32 = 1.55;

/// Target identifier letting copy buttons look up body/code/table source text on click without cloning per frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CopyTarget {
    Message(usize),
    CanvasPreview,
    SwarmBoard(usize),
}

/// Precomputed metadata to avoid rescanning line count and format on every frame when rendering Canvas cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ArtifactRenderMeta {
    pub(crate) line_count: usize,
    pub(crate) is_markdown: bool,
    pub(crate) is_html: bool,
}

impl ArtifactRenderMeta {
    pub(crate) fn from_artifact(art: &TurnArtifact) -> Self {
        let trimmed_head = art.content.trim_start();
        let is_html = art.language.eq_ignore_ascii_case("html")
            || art.language.eq_ignore_ascii_case("htm")
            || starts_with_ignore_ascii_case(trimmed_head, "<!doctype html")
            || starts_with_ignore_ascii_case(trimmed_head, "<html");
        Self {
            line_count: art.content.lines().count(),
            is_markdown: is_markdown_artifact(art),
            is_html,
        }
    }
}

/// Context used to match inline generated images and Canvas artifacts during markdown rendering.
pub(crate) struct RenderContext<'a> {
    pub(crate) message_idx: usize,
    pub(crate) copy_target: CopyTarget,
    pub(crate) generated_images: &'a [GeneratedImage],
    pub(crate) artifacts: &'a [TurnArtifact],
    pub(crate) artifact_metas: &'a [ArtifactRenderMeta],
    pub(crate) image_cache: &'a HashMap<String, image::Handle>,
    pub(crate) failed_images: &'a HashSet<String>,
    pub(crate) inflight_images: &'a HashSet<String>,
    pub(crate) loading_phase: f32,
}

/// Splits raw markdown into rich markdown, custom GFM table, generated image, local image/file, and Canvas placeholder blocks.
pub(crate) struct ParsedMarkdown {
    pub(super) blocks: Vec<MarkdownBlock>,
    pub(super) image_ref_count: usize,
    pub(super) canvas_ref_count: usize,
    pub(super) local_images: Vec<LocalImageRef>,
    pub(super) local_files: Vec<LocalFileRef>,
}

#[derive(Debug, Clone)]
pub(super) struct LocalImageRef {
    pub(super) alt: String,
    pub(super) path: std::path::PathBuf,
    pub(super) uri: String,
    pub(super) rendered_inline: bool,
}

#[derive(Debug, Clone)]
pub(super) struct LocalFileRef {
    pub(super) label: String,
    pub(super) path: std::path::PathBuf,
}

pub(super) enum MarkdownBlock {
    Rich(Box<markdown::Content>),
    Table(ParsedTable),
    MathBlock {
        source: String,
        nodes: Vec<crate::math_render::MathNode>,
    },
    GeneratedImageRef(usize),
    CanvasRef(usize),
    LocalImage(usize),
}

pub(super) fn make_math_block(src: &str) -> MarkdownBlock {
    let trimmed = src.trim();
    MarkdownBlock::MathBlock {
        source: trimmed.to_string(),
        nodes: crate::math_render::parse_math(trimmed),
    }
}

/// Strips optional blockquote (`> `) or list item (`- `, `* `, `+ `, `1. `) prefix
/// so display math inside lists or blockquotes parses as `MathBlock`.
pub(super) fn strip_math_line_prefix(trimmed: &str) -> &str {
    let mut s = trimmed;
    loop {
        if let Some(rest) = s.strip_prefix('>') {
            s = rest.trim_start();
            continue;
        }
        if let Some(rest) = s
            .strip_prefix("- ")
            .or_else(|| s.strip_prefix("* "))
            .or_else(|| s.strip_prefix("+ "))
        {
            s = rest.trim_start();
            continue;
        }
        let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            let after_digits = &s[digits..];
            if let Some(rest) = after_digits
                .strip_prefix(". ")
                .or_else(|| after_digits.strip_prefix(") "))
            {
                s = rest.trim_start();
                continue;
            }
        }
        break;
    }
    s
}

/// If `s` ends with `close_delim` (`"$$"` or `"\\]"`) optionally followed by sentence
/// punctuation (`.`, `,`, `;`, `:`, `!`, `?`), returns the slice before `close_delim`.
pub(super) fn strip_math_close_with_punct<'a>(s: &'a str, close_delim: &str) -> Option<&'a str> {
    let stripped = s.trim_end_matches(|c: char| {
        c.is_whitespace() || matches!(c, '.' | ',' | ';' | ':' | '!' | '?')
    });
    stripped.strip_suffix(close_delim)
}

/// Returns `true` only if `path` is inside an allowlisted cache/temp/runtime preview root
/// and does not traverse parent directories or target sensitive locations.
pub(crate) fn is_safe_local_preview_path(path: &std::path::Path) -> bool {
    use std::path::Component;

    if !path.is_absolute() {
        return false;
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    let candidate = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());

    let path_str = candidate.to_string_lossy();
    let blocked_prefixes = ["/etc", "/proc", "/sys", "/dev", "/root", "/boot"];
    if blocked_prefixes.iter().any(|p| candidate.starts_with(p)) {
        return false;
    }
    let blocked_segments = [
        "/.ssh",
        "/.gnupg",
        "/.config",
        "/.aws",
        "/.kube",
        "/.netrc",
        "/.local/share/keyrings",
    ];
    if blocked_segments
        .iter()
        .any(|seg| path_str.contains(&format!("{seg}/")) || path_str.ends_with(seg))
    {
        return false;
    }

    let mut allowed_roots: Vec<std::path::PathBuf> = vec![std::env::temp_dir()];
    if let Ok(xdg_cache) = std::env::var("XDG_CACHE_HOME")
        && !xdg_cache.trim().is_empty()
    {
        allowed_roots.push(std::path::PathBuf::from(xdg_cache));
    } else if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        allowed_roots.push(std::path::PathBuf::from(home).join(".cache"));
    }
    if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR")
        && !runtime.trim().is_empty()
    {
        allowed_roots.push(std::path::PathBuf::from(runtime));
    }

    allowed_roots.iter().any(|root| {
        let canon_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        candidate.starts_with(&canon_root)
    })
}

/// Validates link URLs before forwarding them to `Message::LinkClicked`.
/// Only allows `http://`, `https://`, `mailto:`, and allowlisted local preview `file://` URLs.
pub(crate) fn is_safe_link_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
        return true;
    }
    if lower.starts_with("file://") {
        return crate::filepicker::file_uri_to_path(trimmed)
            .is_some_and(|p| is_safe_local_preview_path(&p));
    }
    false
}

pub(super) fn sanitize_link_click(url: markdown::Uri) -> Message {
    if is_safe_link_url(&url) {
        Message::LinkClicked(url)
    } else {
        Message::LinkClicked(String::new())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TableAlign {
    Left,
    Center,
    Right,
}

pub(super) struct ParsedTable {
    pub(super) raw_markdown: String,
    pub(super) alignments: Vec<TableAlign>,
    /// Each header cell stores markdown lines split on `<br>`.
    pub(super) headers: Vec<Vec<markdown::Content>>,
    /// Each data-row cell also stores markdown lines split on `<br>`.
    pub(super) rows: Vec<Vec<Vec<markdown::Content>>>,
    /// Preferred width per column (px).
    pub(super) col_widths: Vec<f32>,
    /// Column weights for `Length::FillPortion` when the table fits within the available width.
    pub(super) col_portions: Vec<u16>,
    /// Whether the table has enough columns or width to actually require horizontal scrolling.
    pub(super) needs_hscroll: bool,
}

