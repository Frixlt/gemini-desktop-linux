#![allow(unused_imports)]
use super::*;
use iced::widget::column;


pub(crate) fn format_error_banner_text(err: &str) -> Cow<'_, str> {
    let needs_normalize = err.contains(['\n', '\r', '\t']);
    if !needs_normalize && err.chars().count() <= MAX_ERROR_BANNER_CHARS {
        return Cow::Borrowed(err);
    }
    let mut out = String::with_capacity(err.len().min(MAX_ERROR_BANNER_CHARS + 4));
    let mut count = 0usize;
    let mut prev_space = true;
    let mut truncated = false;
    for ch in err.chars() {
        let normalized = if ch.is_whitespace() { ' ' } else { ch };
        if normalized == ' ' && prev_space {
            continue;
        }
        if count >= MAX_ERROR_BANNER_CHARS {
            truncated = true;
            break;
        }
        out.push(normalized);
        count += 1;
        prev_space = normalized == ' ';
    }
    let trimmed = out.trim_end();
    if truncated {
        Cow::Owned(format!("{trimmed}…"))
    } else {
        Cow::Owned(trimmed.to_string())
    }
}


/// Returns true if the activity is a completed standard background Google Search call.
pub(super) fn is_passive_web_search_activity(act: &crate::ipc::RemoteToolActivity) -> bool {
    !act.policy_blocked
        && act.action.is_empty()
        && (act.id.eq_ignore_ascii_case("google")
            || act.name.eq_ignore_ascii_case("google search"))
}

/// Returns true if the status text refers to a standard background Google Search.
pub(super) fn is_passive_web_search_status(status: &str) -> bool {
    let s = status.trim();
    s.eq_ignore_ascii_case("searching the web")
        || s.eq_ignore_ascii_case("google search")
        || crate::i18n::is_web_search_label(s)
}

pub(super) fn format_compact_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub(super) fn truncate_filename_preserve_ext(name: &str, max_chars: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= max_chars || max_chars < 6 {
        return name.to_string();
    }
    if let Some(dot) = name.rfind('.')
        && dot > 0
    {
        let ext: Vec<char> = name[dot..].chars().collect();
        if ext.len() <= 8 && ext.len() + 4 < max_chars {
            let keep = max_chars - ext.len() - 1;
            let stem: String = chars[..keep].iter().collect();
            let ext_str: String = ext.iter().collect();
            return format!("{stem}…{ext_str}");
        }
    }
    let keep = max_chars.saturating_sub(1);
    let prefix: String = chars[..keep].iter().collect();
    format!("{prefix}…")
}

pub(super) fn composer_char_width_px(ch: char) -> f32 {
    let cp = ch as u32;
    if (0x1100..=0x11FF).contains(&cp)
        || (0x2E80..=0x9FFF).contains(&cp)
        || (0xAC00..=0xD7AF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0xFE10..=0xFE6F).contains(&cp)
        || (0xFF01..=0xFF60).contains(&cp)
        || (0x1F300..=0x1FAFF).contains(&cp)
    {
        14.5
    } else if ch == ' ' || ch == '\t' {
        4.4
    } else if matches!(
        ch,
        '.' | ','
            | ':'
            | ';'
            | '!'
            | '|'
            | '\''
            | 'i'
            | 'l'
            | 'I'
            | '1'
            | '('
            | ')'
            | '['
            | ']'
    ) {
        4.6
    } else if ch.is_uppercase()
        || matches!(
            ch,
            'm' | 'w' | 'M' | 'W' | 'ж' | 'ш' | 'щ' | 'ю' | 'ф' | 'Ж' | 'Ш' | 'Щ' | 'Ю' | 'Ф'
        )
    {
        9.2
    } else {
        7.6
    }
}

pub(super) fn estimate_composer_visual_lines(
    composer: &text_editor::Content,
    editor_inner_w: f32,
    max_lines: usize,
) -> usize {
    let max_lines = max_lines.max(1);
    let max_w = editor_inner_w.max(120.0);
    let mut total = 0usize;

    for line in composer.lines() {
        let text = line.text;
        if text.is_empty() {
            total += 1;
            if total >= max_lines {
                return max_lines;
            }
            continue;
        }

        let mut line_w = 0.0f32;
        let mut word_w = 0.0f32;
        total += 1;

        for ch in text.chars() {
            let cw = composer_char_width_px(ch);
            if ch.is_whitespace() {
                if line_w + word_w > max_w && line_w > 0.0 {
                    total += 1;
                    if total >= max_lines {
                        return max_lines;
                    }
                    line_w = word_w;
                } else {
                    line_w += word_w;
                }
                word_w = 0.0;
                line_w += cw;
                if line_w > max_w {
                    total += 1;
                    if total >= max_lines {
                        return max_lines;
                    }
                    line_w = 0.0;
                }
            } else {
                word_w += cw;
                if word_w > max_w {
                    if line_w > 0.0 {
                        total += 1;
                        if total >= max_lines {
                            return max_lines;
                        }
                        line_w = 0.0;
                    }
                    total += 1;
                    if total >= max_lines {
                        return max_lines;
                    }
                    word_w = cw;
                }
            }
        }
        if word_w > 0.0 && line_w + word_w > max_w && line_w > 0.0 {
            total += 1;
        }
        if total >= max_lines {
            return max_lines;
        }
    }

    total.clamp(1, max_lines)
}

pub(super) fn font_mono() -> iced::Font {
    iced::Font::MONOSPACE
}

pub(super) fn format_duration_human(ms: i64, loc: crate::i18n::Locale) -> String {
    let ms = ms.max(0);
    if ms < 1000 {
        return match loc {
            crate::i18n::Locale::Ru => format!("{ms} мс"),
            _ => format!("{ms}ms"),
        };
    }
    let total_secs = (ms + 500) / 1000;
    if total_secs < 60 {
        return match loc {
            crate::i18n::Locale::Ru => format!("{total_secs} с"),
            crate::i18n::Locale::Ko => format!("{total_secs}초"),
            crate::i18n::Locale::Ja => format!("{total_secs}秒"),
            crate::i18n::Locale::Zh => format!("{total_secs}秒"),
            crate::i18n::Locale::En => format!("{total_secs}s"),
        };
    }
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    match loc {
        crate::i18n::Locale::Ru => {
            if secs == 0 {
                format!("{mins} мин")
            } else {
                format!("{mins} мин {secs} с")
            }
        }
        crate::i18n::Locale::Ko => {
            if secs == 0 {
                format!("{mins}분")
            } else {
                format!("{mins}분 {secs}초")
            }
        }
        crate::i18n::Locale::Ja => {
            if secs == 0 {
                format!("{mins}分")
            } else {
                format!("{mins}分{secs}秒")
            }
        }
        crate::i18n::Locale::Zh => {
            if secs == 0 {
                format!("{mins}分")
            } else {
                format!("{mins}分{secs}秒")
            }
        }
        crate::i18n::Locale::En => {
            if secs == 0 {
                format!("{mins}m")
            } else {
                format!("{mins}m {secs}s")
            }
        }
    }
}

pub(super) fn format_tool_duration(ms: i64, loc: crate::i18n::Locale) -> String {
    let ms = ms.max(0);
    if ms < 1000 {
        return match loc {
            crate::i18n::Locale::Ru => format!("{ms} мс"),
            _ => format!("{ms}ms"),
        };
    }
    if ms < 10_000 {
        let secs = ms as f64 / 1000.0;
        return match loc {
            crate::i18n::Locale::Ru => format!("{secs:.1} с"),
            crate::i18n::Locale::Ko => format!("{secs:.1}초"),
            crate::i18n::Locale::Ja => format!("{secs:.1}秒"),
            crate::i18n::Locale::Zh => format!("{secs:.1}秒"),
            crate::i18n::Locale::En => format!("{secs:.1}s"),
        };
    }
    format_duration_human(ms, loc)
}

pub(super) fn encode_file_url(path: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(path.len() + 16);
    out.push_str("file://");
    for b in path.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

