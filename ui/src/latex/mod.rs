#![allow(unused_imports)]
//! Лёгкий рекурсивный конвертер LaTeX-формул (`$...$`, `$$...$$`, `\(...\)`, `\[...\]`)
//! в читаемый Unicode-текст для отображения внутри выделяемого Markdown-рендерера.

/// Конвертирует LaTeX-выражение (без внешних `$` / `$$`) в читаемый Unicode.
mod part_2;
#[allow(unused_imports)]
pub use part_2::*;
mod part_3;
#[allow(unused_imports)]
pub use part_3::*;
#[cfg(test)]
mod suite_tests;

pub(crate) fn render_latex_expr(src: &str) -> String {
    let chars: Vec<char> = src.trim().chars().collect();
    let mut pos = 0usize;
    let out = parse_sequence(&chars, &mut pos, None);
    cleanup_spaces(&out)
}
/// Заменяет inline-формулы (`$...$`, встроенные `$$...$$`, `\(...\)`) в одной строке Markdown
/// вне инлайн-кода (`` `...` ``), не затрагивая денежные суммы вроде `$10` или `$19.99`.
pub(crate) fn replace_inline_latex(line: &str) -> String {
    if !line.contains('$') && !line.contains("\\(") && !line.contains("\\[") {
        return line.to_string();
    }

    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;
    let mut in_code_ticks = 0usize;

    while i < len {
        // Инлайн-код не трогаем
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

        // Экранированный доллар `\$` -> оставляем как есть для CommonMark
        if chars[i] == '\\' && i + 1 < len && chars[i + 1] == '$' {
            out.push('\\');
            out.push('$');
            i += 2;
            continue;
        }

        // `\(...\)` и `\[...\]`
        if chars[i] == '\\' && i + 1 < len && (chars[i + 1] == '(' || chars[i + 1] == '[') {
            let close_ch = if chars[i + 1] == '(' { ')' } else { ']' };
            if let Some(end_idx) = find_escaped_close(&chars, i + 2, close_ch) {
                let inner: String = chars[i + 2..end_idx].iter().collect();
                if !inner.trim().is_empty() {
                    let rendered = render_latex_expr(&inner);
                    push_safe_math(&mut out, &rendered);
                    i = end_idx + 2;
                    continue;
                }
            }
        }

        // Встроенный `$$...$$` внутри строки
        if chars[i] == '$' && i + 1 < len && chars[i + 1] == '$' {
            if let Some(end_idx) = find_double_dollar_close(&chars, i + 2) {
                let inner: String = chars[i + 2..end_idx].iter().collect();
                if !inner.trim().is_empty() {
                    let rendered = render_latex_expr(&inner);
                    push_safe_math(&mut out, &rendered);
                    i = end_idx + 2;
                    continue;
                }
            }
            out.push_str("$$");
            i += 2;
            continue;
        }

        // Inline `$...$`
        if chars[i] == '$' {
            if let Some(end_idx) = find_inline_dollar_close(&chars, i + 1) {
                let inner: String = chars[i + 1..end_idx].iter().collect();
                if looks_like_math(&inner) {
                    let rendered = render_latex_expr(&inner);
                    push_safe_math(&mut out, &rendered);
                    i = end_idx + 1;
                    continue;
                }
            }
            out.push('$');
            i += 1;
            continue;
        }

        out.push(chars[i]);
        i += 1;
    }

    out
}
/// Экранирует символы, которые CommonMark может случайно воспринять как разметку
/// (`*`, `_`, `<`, `>`, `[`, `]`, `~`, `` ` ``, `\n`), если они остались в отрендеренной формуле.
pub(super) fn push_safe_math(out: &mut String, rendered: &str) {
    for ch in rendered.chars() {
        match ch {
            '\n' => out.push(' '),
            '*' | '_' | '<' | '>' | '[' | ']' | '~' | '`' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
}
pub(super) fn find_escaped_close(chars: &[char], start: usize, close_ch: char) -> Option<usize> {
    let mut j = start;
    while j + 1 < chars.len() {
        if chars[j] == '\\' && chars[j + 1] == close_ch {
            return Some(j);
        }
        j += 1;
    }
    None
}
pub(super) fn find_double_dollar_close(chars: &[char], start: usize) -> Option<usize> {
    let mut j = start;
    while j + 1 < chars.len() {
        if chars[j] == '\\' {
            j += 2;
            continue;
        }
        if chars[j] == '$' && chars[j + 1] == '$' {
            return Some(j);
        }
        j += 1;
    }
    None
}
pub(super) fn find_inline_dollar_close(chars: &[char], start: usize) -> Option<usize> {
    if start >= chars.len() || chars[start].is_whitespace() || chars[start] == '$' {
        return None;
    }
    let mut j = start;
    while j < chars.len() {
        let c = chars[j];
        if c == '\n' {
            return None;
        }
        if c == '\\' {
            j += 2;
            continue;
        }
        if c == '$' {
            if j > start && !chars[j - 1].is_whitespace() {
                // Если сразу после закрывающего `$` идёт цифра (например `$10-$20`), это не формула
                if j + 1 < chars.len() && chars[j + 1].is_ascii_digit() {
                    return None;
                }
                return Some(j);
            }
            return None;
        }
        j += 1;
    }
    None
}
pub(super) fn looks_like_math(inner: &str) -> bool {
    let t = inner.trim();
    if t.is_empty() {
        return false;
    }
    // Явная денежная сумма вроде `19.99`, `1,000` или выражение с пробелами/знаками
    if t.chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' '))
    {
        // Закрытый `$N$` с коротким целым числом (`$1$`, `$8$`, `$5$`, `$2$`) — это inline-math,
        // а не цена (`$19.99`, `$1,000`, `$10-$20` и незакрытый `$10` уже отсеяны).
        if !t.is_empty() && t.len() <= 6 && t.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
        // Перечисление коротких чисел через запятую с пробелом (`$1, 2, 3$`), в отличие от `$1,000`.
        if t.contains(", ") {
            let parts: Vec<&str> = t.split(',').map(str::trim).collect();
            return parts.len() >= 2
                && parts
                    .iter()
                    .all(|p| !p.is_empty() && p.len() <= 4 && p.chars().all(|c| c.is_ascii_digit()));
        }
        return false;
    }
    // Если есть LaTeX-команды, группировки `{...}`, операторы, степени/индексы или скобки — это математика
    if t.contains('\\')
        || t.contains('{')
        || t.contains('}')
        || t.contains('|')
        || t.contains('^')
        || t.contains('_')
        || t.contains('=')
        || t.contains('+')
        || t.contains('-')
        || t.contains('<')
        || t.contains('>')
        || t.contains('(')
        || t.contains(')')
        || t.contains('[')
        || t.contains(']')
        || t.contains('/')
        || t.contains('\'')
    {
        return true;
    }
    // Одиночная буква или математический идентификатор типа `$x$`, `$Var$`, `$Cov$`, `$Exp$`, `$argmax$`
    t.chars().count() <= 12 && t.chars().all(|c| c.is_ascii_alphabetic())
}
pub(super) fn parse_sequence(chars: &[char], pos: &mut usize, stop_char: Option<char>) -> String {
    let mut out = String::new();
    while *pos < chars.len() {
        let c = chars[*pos];
        if Some(c) == stop_char {
            *pos += 1;
            break;
        }

        match c {
            '{' => {
                *pos += 1;
                let inner = parse_sequence(chars, pos, Some('}'));
                out.push_str(&inner);
            }
            '}' => {
                *pos += 1;
                break;
            }
            '^' => {
                *pos += 1;
                let arg = parse_atom(chars, pos);
                push_superscript(&mut out, &arg);
            }
            '_' => {
                *pos += 1;
                let arg = parse_atom(chars, pos);
                push_subscript(&mut out, &arg);
            }
            '\\' => {
                *pos += 1;
                parse_command(chars, pos, &mut out);
            }
            '\'' => {
                *pos += 1;
                out.push('′');
            }
            '~' => {
                *pos += 1;
                out.push(' ');
            }
            _ => {
                *pos += 1;
                out.push(c);
            }
        }
    }
    out
}
pub(super) fn parse_atom(chars: &[char], pos: &mut usize) -> String {
    skip_spaces(chars, pos);
    if *pos >= chars.len() {
        return String::new();
    }
    if chars[*pos] == '{' {
        *pos += 1;
        return parse_sequence(chars, pos, Some('}'));
    }
    if chars[*pos] == '\\' {
        *pos += 1;
        let mut buf = String::new();
        parse_command(chars, pos, &mut buf);
        return buf;
    }
    let ch = chars[*pos];
    *pos += 1;
    ch.to_string()
}
pub(super) fn skip_spaces(chars: &[char], pos: &mut usize) {
    while *pos < chars.len() && chars[*pos].is_whitespace() {
        *pos += 1;
    }
}
