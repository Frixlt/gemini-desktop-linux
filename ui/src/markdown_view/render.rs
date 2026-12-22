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


pub(crate) fn view<'a>(
    parsed: &'a ParsedMarkdown,
    settings: markdown::Settings,
    palette: &'a AppTheme,
    locale: Locale,
    ctx: RenderContext<'a>,
) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::with_capacity(parsed.blocks.len() + 2);
    for (block_idx, block) in parsed.blocks.iter().enumerate() {
        let viewer = GeminiMarkdownViewer {
            palette,
            locale,
            in_table: false,
            table_align: None,
            copy_target: ctx.copy_target,
            block_idx,
        };
        match block {
            MarkdownBlock::Rich(content) => {
                let mut code_cursor = 0usize;
                children.push(viewer.render_items(settings, content.items(), 0, &mut code_cursor));
            }
            MarkdownBlock::Table(tbl) => {
                children.push(viewer.render_custom_table(settings, tbl));
            }
            MarkdownBlock::MathBlock { source, nodes } => {
                children.push(crate::math_render::render_math_nodes(
                    nodes,
                    source,
                    palette.text_primary,
                    17.5,
                ));
            }
            MarkdownBlock::GeneratedImageRef(img_idx) => {
                children.push(viewer.render_generated_image_slot(*img_idx, &ctx));
            }
            MarkdownBlock::CanvasRef(canvas_idx) => {
                children.push(viewer.render_canvas_card(*canvas_idx, &ctx));
            }
            MarkdownBlock::LocalImage(local_idx) => {
                if let Some(img_ref) = parsed.local_images.get(*local_idx) {
                    children.push(viewer.render_local_image_slot(img_ref, &ctx));
                }
            }
        }
    }

    let slot_viewer = GeminiMarkdownViewer {
        palette,
        locale,
        in_table: false,
        table_align: None,
        copy_target: ctx.copy_target,
        block_idx: 0,
    };

    // Append any remaining generated images that lacked a placeholder in the body.
    if ctx.generated_images.len() > parsed.image_ref_count {
        for idx in parsed.image_ref_count..ctx.generated_images.len() {
            children.push(slot_viewer.render_generated_image_slot(idx, &ctx));
        }
    }
    // Append any remaining Canvas artifacts not mapped to a placeholder as cards at the bottom.
    if ctx.artifacts.len() > parsed.canvas_ref_count {
        for idx in parsed.canvas_ref_count..ctx.artifacts.len() {
            children.push(slot_viewer.render_canvas_card(idx, &ctx));
        }
    }
    // Show local images referenced via regular links (`[name](file:///....png)`) as inline preview cards.
    for img_ref in parsed.local_images.iter().filter(|img| !img.rendered_inline) {
        children.push(slot_viewer.render_local_image_slot(img_ref, &ctx));
    }
    // Show local file links (`[Body-v6.blend](file:///...)`) as clickable file chips.
    if !parsed.local_files.is_empty() {
        children.push(slot_viewer.render_local_file_chips(&parsed.local_files));
    }

    column(children).spacing(settings.spacing).width(Fill).into()
}

pub(crate) fn generated_image_cache_key(url: &str) -> String {
    format!("gen_img:{url}")
}

pub(crate) fn local_image_cache_key(path: &std::path::Path) -> String {
    format!("local_img:{}", path.display())
}

pub(crate) fn turn_attachment_cache_key(url: &str) -> String {
    format!("turn_att:{url}")
}

pub(super) fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

pub(super) fn contains_br_tag_ci(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 4 {
        return false;
    }
    for i in 0..=bytes.len() - 4 {
        if bytes[i] == b'<'
            && bytes[i + 1].eq_ignore_ascii_case(&b'b')
            && bytes[i + 2].eq_ignore_ascii_case(&b'r')
            && matches!(bytes[i + 3], b'>' | b'/' | b' ')
        {
            return true;
        }
    }
    false
}

/// Returns true if a Canvas artifact is a markdown document (e.g., a Deep Research report).
pub(crate) fn is_markdown_artifact(art: &TurnArtifact) -> bool {
    let lang = art.language.trim();
    if lang.eq_ignore_ascii_case("markdown") || lang.eq_ignore_ascii_case("md") {
        return true;
    }
    if !lang.is_empty() {
        return false;
    }
    let trimmed = art.content.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    if starts_with_ignore_ascii_case(trimmed, "<!doctype html")
        || starts_with_ignore_ascii_case(trimmed, "<html")
        || starts_with_ignore_ascii_case(trimmed, "<?xml")
        || trimmed.starts_with('{')
        || trimmed.starts_with('[')
        || trimmed.starts_with("import ")
        || trimmed.starts_with("package ")
        || trimmed.starts_with("function ")
        || trimmed.starts_with("def ")
        || trimmed.starts_with("class ")
        || trimmed.starts_with("fn ")
    {
        return false;
    }
    trimmed.starts_with("# ")
        || trimmed.starts_with("## ")
        || trimmed.starts_with("### ")
        || trimmed.contains("\n## ")
        || trimmed.contains("\n### ")
        || (trimmed.contains("**") && trimmed.contains('\n'))
}

#[derive(Clone, Copy)]
pub(super) struct GeminiMarkdownViewer<'p> {
    pub(super) palette: &'p AppTheme,
    pub(super) locale: Locale,
    pub(super) in_table: bool,
    pub(super) table_align: Option<alignment::Horizontal>,
    pub(super) copy_target: CopyTarget,
    pub(super) block_idx: usize,
}


impl<'a, 'p: 'a> markdown::Viewer<'a, Message> for GeminiMarkdownViewer<'p> {
    fn on_link_click(url: markdown::Uri) -> Message {
        sanitize_link_click(url)
    }

    fn image(
        &self,
        settings: markdown::Settings,
        url: &'a markdown::Uri,
        title: &'a str,
        alt: &markdown::Text,
    ) -> Element<'a, Message> {
        self.render_image(settings, url, title, alt)
    }

    fn heading(
        &self,
        settings: markdown::Settings,
        level: &'a markdown::HeadingLevel,
        text_item: &'a markdown::Text,
        index: usize,
    ) -> Element<'a, Message> {
        self.render_heading(settings, level, text_item, index)
    }

    fn paragraph(
        &self,
        settings: markdown::Settings,
        text_item: &markdown::Text,
    ) -> Element<'a, Message> {
        self.render_paragraph(settings, text_item)
    }

    fn code_block(
        &self,
        settings: markdown::Settings,
        language: Option<&'a str>,
        code: &'a str,
        lines: &'a [markdown::Text],
    ) -> Element<'a, Message> {
        self.render_code_block(settings, language, code, lines, 0)
    }

    fn unordered_list(
        &self,
        settings: markdown::Settings,
        bullets: &'a [markdown::Bullet],
    ) -> Element<'a, Message> {
        let mut cursor = 0usize;
        self.render_unordered_list(settings, bullets, 0, &mut cursor)
    }

    fn ordered_list(
        &self,
        settings: markdown::Settings,
        start: u64,
        bullets: &'a [markdown::Bullet],
    ) -> Element<'a, Message> {
        let mut cursor = 0usize;
        self.render_ordered_list(settings, start, bullets, 0, &mut cursor)
    }

    fn quote(
        &self,
        settings: markdown::Settings,
        contents: &'a [markdown::Item],
    ) -> Element<'a, Message> {
        let mut cursor = 0usize;
        self.render_quote(settings, contents, 0, &mut cursor)
    }

    fn rule(&self, _settings: markdown::Settings) -> Element<'a, Message> {
        self.render_rule()
    }

    fn table(
        &self,
        settings: markdown::Settings,
        columns: &'a [markdown::Column],
        rows: &'a [markdown::Row],
    ) -> Element<'a, Message> {
        self.render_table(settings, columns, rows)
    }
}

