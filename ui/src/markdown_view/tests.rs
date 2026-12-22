#![allow(unused_imports)]
use super::*;
    use super::{
        MarkdownBlock, ParsedMarkdown, is_parenthesized_citation_span, preprocess_markdown,
        split_cell_br_lines,
    };
    use iced::widget::markdown;

    #[test]
    fn light_code_token_colors_are_readable_on_light_surface() {
        use super::light_code_token_color;
        use crate::theme::AppTheme;
        use iced::Color;

        fn linear(v: f32) -> f32 {
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        }
        fn rel_lum(c: Color) -> f32 {
            0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
        }
        fn contrast(a: Color, b: Color) -> f32 {
            let (hi, lo) = if rel_lum(a) > rel_lum(b) { (a, b) } else { (b, a) };
            (rel_lum(hi) + 0.05) / (rel_lum(lo) + 0.05)
        }

        let pal = AppTheme::fallback(false);
        // All Base16 Ocean syntax tokens plus an arbitrary pastel outside the palette.
        let tokens = [
            0xbf616a, 0xd08770, 0xebcb8b, 0xa3be8c, 0x96b5b4, 0x8fa1b3, 0xb48ead, 0xab7967,
            0x65737e, 0xc0c5ce, 0xa7adba, 0xffd1dc, 0xb5ead7,
        ];
        for token in tokens {
            let src = Color::from_rgb8((token >> 16) as u8, (token >> 8) as u8, token as u8);
            let mapped = light_code_token_color(src, pal.text_code);
            let ratio = contrast(mapped, pal.bg_code);
            assert!(ratio >= 4.3, "#{token:06x} contrast {ratio:.2}");
        }
        // Semantic hues are preserved (e.g., keywords stay purple, strings stay green).
        let keyword = light_code_token_color(Color::from_rgb8(0xb4, 0x8e, 0xad), pal.text_code);
        assert!(keyword.b > keyword.g && keyword.r > keyword.g);
        let string = light_code_token_color(Color::from_rgb8(0xa3, 0xbe, 0x8c), pal.text_code);
        assert!(string.g > string.r && string.g > string.b);
        // Already-dark colors are left untouched.
        let dark = Color::from_rgb8(0x2b, 0x30, 0x3b);
        assert_eq!(light_code_token_color(dark, pal.text_code), dark);
    }

    #[test]
    fn cjk_punctuation_adjacent_bold_parsing_fix() {
        let src = "**企業(Anthropic)**が発表した**“RL”**方式。";
        let processed = preprocess_markdown(src);
        assert!(processed.contains(")\u{200B}**が"));
        assert!(processed.contains("た**\u{200B}“RL”\u{200B}**方"));

        let content = markdown::Content::parse(&processed);
        let style = markdown::Style::from_palette(iced::Theme::Light.palette());
        let Some(markdown::Item::Paragraph(p)) = content.items().first() else {
            panic!("expected a paragraph item");
        };
        let rendered: String = p.spans(style).iter().map(|s| s.text.as_ref()).collect();
        assert!(
            !rendered.contains("**"),
            "bold markers must not leak literally: {rendered}"
        );
    }

    #[test]
    fn code_blocks_and_inline_code_preserved_in_preprocess() {
        let src = "body `**code(parens)**x` end\n```rust\nlet s = \"**keep(parens)**y\";\n```\n";
        let processed = preprocess_markdown(src);
        assert_eq!(processed, src);
    }

    #[test]
    fn plain_bold_kept_without_extra_chars() {
        let src = "**What happened (Summary):** plain text and **emphasis** sentence.";
        let processed = preprocess_markdown(src);
        assert_eq!(processed, src);
    }

    #[test]
    fn gfm_table_and_cell_br_line_break_parsing() {
        let src = "Summary.\n\n| Kind | Description |\n| --- | :--- |\n| **1. Simple lookup**<br>`README.md` check | Line one<br/>Line two |\n\nDone.";
        let parsed = ParsedMarkdown::parse(src);
        assert_eq!(parsed.blocks.len(), 3);
        let MarkdownBlock::Table(tbl) = &parsed.blocks[1] else {
            panic!("expected middle block to be a Table");
        };
        assert_eq!(tbl.headers.len(), 2);
        assert_eq!(tbl.rows.len(), 1);
        assert_eq!(tbl.rows[0][0].len(), 2);
        assert_eq!(tbl.rows[0][1].len(), 2);

        // `<br>` inside inline code must not split into a new line.
        assert_eq!(split_cell_br_lines("`<br>` keep<br/>next line"), vec!["`<br>` keep", "next line"]);
    }

    #[test]
    fn generated_image_and_canvas_placeholders_split() {
        let src = "Result.\n\nhttp://googleusercontent.com/image_generation_content/0_868\n\nAlso built an app.\nhttp://googleusercontent.com/immersive_entry_chip/0\n";
        let parsed = ParsedMarkdown::parse(src);
        assert_eq!(parsed.image_ref_count, 1);
        assert_eq!(parsed.canvas_ref_count, 1);
        assert!(parsed
            .blocks
            .iter()
            .any(|b| matches!(b, MarkdownBlock::GeneratedImageRef(0))));
        assert!(parsed
            .blocks
            .iter()
            .any(|b| matches!(b, MarkdownBlock::CanvasRef(0))));
    }

    #[test]
    fn parenthesized_citation_links_distinguished_from_body_links() {
        let src = "See [Official Docs](https://example.com) ([Wowtale](https://wowtale.net), [Yonhap](https://yna.co.kr)).";
        let content = markdown::Content::parse(src);
        let style = markdown::Style::from_palette(iced::Theme::Light.palette());
        let Some(markdown::Item::Paragraph(p)) = content.items().first() else {
            panic!("expected a paragraph");
        };
        let spans: Vec<_> = p.spans(style).iter().cloned().collect();
        let link_flags: Vec<(String, bool)> = spans
            .iter()
            .enumerate()
            .filter(|(_, s)| s.link.is_some())
            .map(|(i, s)| (s.text.to_string(), is_parenthesized_citation_span(&spans, i)))
            .collect();

        assert_eq!(
            link_flags,
            vec![
                ("Official Docs".to_string(), false),
                ("Wowtale".to_string(), true),
                ("Yonhap".to_string(), true),
            ]
        );
    }

    #[test]
    fn body_br_line_break_conversion_and_code_preservation() {
        let src = "Line 1<br>• Line 2<BR />Line 3<br>\nLine 4 `inline <br> keep`\n```html\n<div><br/></div>\n```\n";
        let processed = preprocess_markdown(src);
        assert!(processed.contains("Line 1  \n• Line 2  \nLine 3  \nLine 4"));
        assert!(processed.contains("`inline <br> keep`"));
        assert!(processed.contains("<div><br/></div>"));
    }

    #[test]
    fn short_table_column_widths_fit_within_available_width() {
        let src = "| Item | Value |\n| --- | ---: |\n| A | 10 |\n| B | 20 |\n";
        let parsed = ParsedMarkdown::parse(src);
        let MarkdownBlock::Table(tbl) = &parsed.blocks[0] else {
            panic!("expected a Table block");
        };
        let total: f32 = tbl.col_widths.iter().sum();
        assert!(
            total <= 685.0,
            "total width of short table ({total}) must fit within available width"
        );
    }

    #[test]
    fn markdown_canvas_artifact_detection() {
        use super::is_markdown_artifact;
        use crate::ipc::TurnArtifact;

        let report = TurnArtifact {
            id: String::new(),
            title: "Deep report".into(),
            language: String::new(),
            content: "# **2026 Printer Comparison**\n\nSummary text.".into(),
            url: String::new(),
        };
        assert!(is_markdown_artifact(&report));

        let html = TurnArtifact {
            id: String::new(),
            title: "Game".into(),
            language: String::new(),
            content: "<!DOCTYPE html><html><body>hi</body></html>".into(),
            url: String::new(),
        };
        assert!(!is_markdown_artifact(&html));

        let py = TurnArtifact {
            id: String::new(),
            title: "script.py".into(),
            language: "python".into(),
            content: "# comment\nprint('hi')".into(),
            url: String::new(),
        };
        assert!(!is_markdown_artifact(&py));
    }

    #[test]
    fn trailing_paragraph_incremental_push_delta_and_deferred_reparse() {
        let initial = "| Item | Value |\n| --- | --- |\n| A | 1 |\n\nDescription start: ";
        let mut parsed = ParsedMarkdown::parse(initial);
        assert_eq!(parsed.blocks.len(), 2);

        // Plain-text chunks after a table append incrementally in O(delta) without full reparse.
        let full1 = format!("{initial}hello");
        let deferred = parsed.push_delta(false, "hello", &full1, true);
        assert!(!deferred);
        assert_eq!(parsed.blocks.len(), 2);

        // Structural token (`*`) with defer_reparse=true defers reparsing and returns true.
        let full2 = format!("{full1} **bold**");
        let deferred2 = parsed.push_delta(false, " **bold**", &full2, true);
        assert!(deferred2);

        // With defer_reparse=false, reparse immediately and reflect the update.
        let deferred3 = parsed.push_delta(false, " end", &format!("{full2} end"), false);
        assert!(!deferred3);
        assert_eq!(parsed.blocks.len(), 2);
    }

    #[test]
    fn table_and_code_block_index_based_source_lookup() {
        let src = "Header\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n```rust\nfn a() {}\n```\n\nMiddle\n\n```python\nprint(1)\n```\n";
        let parsed = ParsedMarkdown::parse(src);
        assert_eq!(parsed.blocks.len(), 3);

        let tbl_raw = parsed
            .table_raw_markdown(1)
            .expect("block 1 must return table source");
        assert!(tbl_raw.contains("| A | B |"));
        assert!(parsed.table_raw_markdown(0).is_none());

        let code0 = parsed
            .code_block_text(2, 0)
            .expect("block 2 must contain code block 0");
        assert_eq!(code0.trim(), "fn a() {}");

        let code1 = parsed
            .code_block_text(2, 1)
            .expect("block 2 must contain code block 1");
        assert_eq!(code1.trim(), "print(1)");

        assert!(parsed.code_block_text(2, 2).is_none());
    }

    #[test]
    fn chunk_boundary_br_tag_and_image_placeholder_split_detection() {
        let mut parsed = ParsedMarkdown::parse("line one<");
        let full1 = "line one<Br/>line two";
        // Even when `<` and `Br/>` split across chunks, detect as a structural change case-insensitively.
        assert!(parsed.push_delta(false, "Br/>line two", full1, true));

        let mut img_parsed =
            ParsedMarkdown::parse("image: http://googleusercontent.com/image_generation_");
        let full2 = "image: http://googleusercontent.com/image_generation_content/0";
        assert!(img_parsed.push_delta(false, "content/0", full2, true));
    }

    #[test]
    fn large_code_block_parsing_and_source_copy_integrity() {
        let mut src = String::from("```rust\n");
        for i in 1..=120 {
            src.push_str(&format!("let v_{i} = {i};\n"));
        }
        src.push_str("```\n");

        let parsed = ParsedMarkdown::parse(&src);
        let code = parsed
            .code_block_text(0, 0)
            .expect("large code block source lookup must succeed");
        assert!(code.contains("let v_1 = 1;"));
        assert!(code.contains("let v_120 = 120;"));
        assert_eq!(code.lines().count(), 120);
    }

    #[test]
    fn parenthesized_url_link_kept_as_regular_link() {
        use iced::widget::text::Span;
        let spans = vec![
            Span::new("Watch video ("),
            Span::new("https://www.youtube.com/watch?v=23egfamDaWA")
                .link("https://www.youtube.com/watch?v=23egfamDaWA".to_string()),
            Span::new(")"),
        ];
        assert!(!is_parenthesized_citation_span(&spans, 1));

        let cite_spans = vec![
            Span::new("Summary ("),
            Span::new("Wowtale").link("https://wowtale.net".to_string()),
            Span::new(")"),
        ];
        assert!(is_parenthesized_citation_span(&cite_spans, 1));
    }

    #[test]
    fn canvas_artifact_precomputed_metadata_accuracy() {
        use super::ArtifactRenderMeta;
        use crate::ipc::TurnArtifact;

        let md_art = TurnArtifact {
            id: "a1".into(),
            title: "Report".into(),
            language: String::new(),
            content: "# Title\n\nBody line 1\nBody line 2".into(),
            url: String::new(),
        };
        let md_meta = ArtifactRenderMeta::from_artifact(&md_art);
        assert_eq!(md_meta.line_count, 4);
        assert!(md_meta.is_markdown);
        assert!(!md_meta.is_html);

        let html_art = TurnArtifact {
            id: "a2".into(),
            title: "Demo".into(),
            language: String::new(),
            content: "<!DOCTYPE html>\n<html>\n<body>hi</body>\n</html>".into(),
            url: String::new(),
        };
        let html_meta = ArtifactRenderMeta::from_artifact(&html_art);
        assert_eq!(html_meta.line_count, 4);
        assert!(!html_meta.is_markdown);
        assert!(html_meta.is_html);
    }

    #[test]
    fn inline_code_padding_does_not_overlap_adjacent_chars() {
        use super::inline_code_padding_for_span;
        use iced::widget::text::Span;

        // Allow slight horizontal padding only with surrounding whitespace; vertical padding is 0.
        let spaced = vec![
            Span::new("file "),
            Span::new("markdown_view.rs"),
            Span::new(" check"),
        ];
        let p_spaced = inline_code_padding_for_span(&spaced, 1);
        assert_eq!(p_spaced.top, 0.0);
        assert_eq!(p_spaced.bottom, 0.0);
        assert_eq!(p_spaced.left, 2.0);
        assert_eq!(p_spaced.right, 2.0);

        // Clamp padding to 0 on sides flush against adjacent text or parentheses.
        let tight = vec![
            Span::new("("),
            Span::new("theme.rs"),
            Span::new(")in"),
        ];
        let p_tight = inline_code_padding_for_span(&tight, 1);
        assert_eq!(p_tight.left, 0.0);
        assert_eq!(p_tight.right, 0.0);

        // Leading whitespace with trailing flush suffix.
        let ko_particle = vec![
            Span::new("file "),
            Span::new("theme.rs"),
            Span::new("edit here"),
        ];
        let p_ko = inline_code_padding_for_span(&ko_particle, 1);
        assert_eq!(p_ko.left, 2.0);
        assert_eq!(p_ko.right, 0.0);
    }

    #[test]
    fn normal_table_fills_without_hscroll_only_wide_tables_scroll() {
        let normal = "| Item | Description | Notes |\n| --- | --- | --- |\n| A | Normal description | OK |\n";
        let parsed = ParsedMarkdown::parse(normal);
        let MarkdownBlock::Table(tbl) = &parsed.blocks[0] else {
            panic!("expected a Table block");
        };
        assert!(!tbl.needs_hscroll);
        assert_eq!(tbl.col_portions.len(), 3);
        assert!(tbl.col_portions.iter().all(|&p| p >= 1));

        let wide = "| C1 | C2 | C3 | C4 | C5 | C6 |\n| --- | --- | --- | --- | --- | --- |\n| 1 | 2 | 3 | 4 | 5 | 6 |\n";
        let parsed_wide = ParsedMarkdown::parse(wide);
        let MarkdownBlock::Table(tbl_wide) = &parsed_wide.blocks[0] else {
            panic!("expected a wide Table block");
        };
        assert!(tbl_wide.needs_hscroll);
    }

    #[test]
    fn display_math_handles_trailing_punct_and_prefixes_and_preparses_ast() {
        let cases = [
            "$$x^2$$.",
            "$$x^2$$,",
            "$$x^2$$;",
            "- $$x^2$$",
            "> $$x^2$$",
            "> - $$x^2$$.",
            "\\[x^2\\].",
        ];
        for case in cases {
            let parsed = ParsedMarkdown::parse(case);
            assert_eq!(parsed.blocks.len(), 1, "case failed: {case}");
            match &parsed.blocks[0] {
                MarkdownBlock::MathBlock { source, nodes } => {
                    assert_eq!(source, "x^2", "unexpected source for {case}");
                    assert!(!nodes.is_empty(), "AST should be pre-parsed for {case}");
                }
                _ => panic!("expected MathBlock for {case}"),
            }
        }
    }

    #[test]
    fn url_and_local_preview_path_validation() {
        use super::{is_safe_link_url, is_safe_local_preview_path};
        assert!(is_safe_link_url("https://example.com"));
        assert!(is_safe_link_url("http://example.com/a"));
        assert!(is_safe_link_url("mailto:test@example.com"));
        assert!(!is_safe_link_url("javascript:alert(1)"));
        assert!(!is_safe_link_url("data:text/html,<script>alert(1)</script>"));
        assert!(!is_safe_link_url("file:///etc/passwd"));
        assert!(!is_safe_link_url("file:///home/user/.ssh/id_rsa"));
        assert!(!is_safe_link_url("file:///home/user/.config/app/secret"));

        assert!(!is_safe_local_preview_path(std::path::Path::new("/etc/passwd")));
        assert!(!is_safe_local_preview_path(std::path::Path::new("/tmp/../etc/passwd")));
        assert!(!is_safe_local_preview_path(std::path::Path::new("/home/user/.ssh/id_rsa")));
        assert!(is_safe_local_preview_path(&std::env::temp_dir().join("preview.png")));
    }
