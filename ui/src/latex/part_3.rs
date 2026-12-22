#![allow(unused_imports)]
use super::*;

/// Конвертирует LaTeX-выражение (без внешних `$` / `$$`) в читаемый Unicode.
pub(super) fn to_superscript_char(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        'a' => 'ᵃ',
        'b' => 'ᵇ',
        'c' => 'ᶜ',
        'd' => 'ᵈ',
        'e' => 'ᵉ',
        'f' => 'ᶠ',
        'g' => 'ᵍ',
        'h' => 'ʰ',
        'j' => 'ʲ',
        'k' => 'ᵏ',
        'l' => 'ˡ',
        'm' => 'ᵐ',
        'o' => 'ᵒ',
        'p' => 'ᵖ',
        'r' => 'ʳ',
        's' => 'ˢ',
        't' => 'ᵗ',
        'u' => 'ᵘ',
        'v' => 'ᵛ',
        'w' => 'ʷ',
        'x' => 'ˣ',
        'y' => 'ʸ',
        'z' => 'ᶻ',
        'α' => 'ᵅ',
        'β' => 'ᵝ',
        'γ' => 'ᵞ',
        'δ' => 'ᵟ',
        'ε' => 'ᵋ',
        'θ' => 'ᶿ',
        'ι' => 'ᶥ',
        'φ' => 'ᵠ',
        'χ' => 'ᵡ',
        ' ' => ' ',
        _ => return None,
    })
}
pub(super) fn to_subscript_char(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'h' => 'ₕ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'k' => 'ₖ',
        'l' => 'ₗ',
        'm' => 'ₘ',
        'n' => 'ₙ',
        'o' => 'ₒ',
        'p' => 'ₚ',
        'r' => 'ᵣ',
        's' => 'ₛ',
        't' => 'ₜ',
        'u' => 'ᵤ',
        'v' => 'ᵥ',
        'x' => 'ₓ',
        'β' => 'ᵦ',
        'γ' => 'ᵧ',
        'ρ' => 'ᵨ',
        'φ' => 'ᵩ',
        'χ' => 'ᵪ',
        ' ' => ' ',
        _ => return None,
    })
}
pub(super) fn push_superscript(out: &mut String, arg: &str) {
    let trimmed = arg.trim();
    if trimmed.is_empty() {
        return;
    }
    if trimmed.chars().all(|c| to_superscript_char(c).is_some()) {
        for c in trimmed.chars() {
            if let Some(sc) = to_superscript_char(c) {
                out.push(sc);
            }
        }
    } else if trimmed.chars().count() == 1 {
        out.push('^');
        out.push_str(trimmed);
    } else {
        out.push_str("^(");
        out.push_str(trimmed);
        out.push(')');
    }
}
pub(super) fn map_calligraphic_char(c: char) -> char {
    match c {
        'A' => '𝒜',
        'B' => 'ℬ',
        'C' => '𝒞',
        'D' => '𝒟',
        'E' => 'ℰ',
        'F' => 'ℱ',
        'G' => '𝒢',
        'H' => 'ℋ',
        'I' => 'ℐ',
        'J' => '𝒥',
        'K' => '𝒦',
        'L' => 'ℒ',
        'M' => 'ℳ',
        'N' => '𝒩',
        'O' => '𝒪',
        'P' => '𝒫',
        'Q' => '𝒬',
        'R' => 'ℛ',
        'S' => '𝒮',
        'T' => '𝒯',
        'U' => '𝒰',
        'V' => '𝒱',
        'W' => '𝒲',
        'X' => '𝒳',
        'Y' => '𝒴',
        'Z' => '𝒵',
        other => other,
    }
}
pub(super) fn push_subscript(out: &mut String, arg: &str) {
    let trimmed = arg.trim();
    if trimmed.is_empty() {
        return;
    }
    if trimmed.chars().all(|c| to_subscript_char(c).is_some()) {
        for c in trimmed.chars() {
            if let Some(sc) = to_subscript_char(c) {
                out.push(sc);
            }
        }
    } else {
        // Use Unicode subscript parentheses instead of leaking a raw `_` prefix
        // when a Greek or other symbol lacks a dedicated Unicode subscript codepoint.
        out.push('₍');
        for c in trimmed.chars() {
            if let Some(sc) = to_subscript_char(c) {
                out.push(sc);
            } else {
                out.push(c);
            }
        }
        out.push('₎');
    }
}
pub(super) fn push_spaced_op(out: &mut String, sym: &str) {
    if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') {
        out.push(' ');
    }
    out.push_str(sym);
    out.push(' ');
}
pub(super) fn cleanup_spaces(s: &str) -> String {
    // Убираем лишние двойные пробелы после операторов, сохраняя `\quad`/`\qquad` (используем `\u{2002}` не нужно, просто схлопываем `  ` после стрелок)
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == ' ' {
            // После оператора `push_spaced_op` уже добавил пробел; второй пробел из исходника пропускаем
            if out.ends_with(' ')
                && out.len() >= 2
                && out.trim_end_matches(' ').ends_with([
                    '⇒', '⇐', '⇔', '⟶', '⟵', '⟷', '→', '←', '↔', '↦', '|', '∤', '∖',
                ])
            {
                i += 1;
                continue;
            }
            out.push(' ');
            i += 1;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out.trim().to_string()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    pub(super) fn renders_laplace_examples_from_screenshot() {
        let s1 = replace_inline_latex(
            r"$\frac{1}{u(u+1)} = \frac{A}{u} + \frac{B}{u+1} \implies 1 = A(u+1) + Bu$:",
        );
        assert!(!s1.contains('$'));
        assert!(!s1.contains("\\frac"));
        assert!(!s1.contains("\\implies"));
        assert!(s1.contains('⇒'));
        assert!(s1.contains("1/(u(u+1))"));

        let s2 = replace_inline_latex(
            r"$\frac{s}{s^2 + 1} \longrightarrow \cos t$",
        );
        assert_eq!(s2, "s/(s² + 1) ⟶ cos t");

        let s3 = replace_inline_latex(
            r"Реши задачу Коши: $$y'' - y = 2e^{2t}, \qquad y(0) = 0, \quad y'(0) = 1.$$",
        );
        assert!(!s3.contains("$$"));
        assert!(!s3.contains("\\qquad"));
        assert!(s3.contains("2e²ᵗ"));
    }

    #[test]
    pub(super) fn preserves_currency_and_inline_code() {
        assert_eq!(
            replace_inline_latex("Цена $10 или от $19.99 до $49.99."),
            "Цена $10 или от $19.99 до $49.99."
        );
        assert_eq!(
            replace_inline_latex("Код `$a + b$` не трогаем, а $a + b$ рендерим."),
            "Код `$a + b$` не трогаем, а a + b рендерим."
        );
    }

    #[test]
    pub(super) fn greek_subscripts_do_not_leak_raw_underscore() {
        let xi = replace_inline_latex(r"$p_\xi(x)$");
        assert!(!xi.contains('_'), "unexpected underscore in {xi}");
        assert_eq!(xi, "p₍ξ₎(x)");

        let eta = replace_inline_latex(r"$p_\eta(y)$");
        assert!(!eta.contains('_'), "unexpected underscore in {eta}");
        assert_eq!(eta, "p₍η₎(y)");

        let zeta = replace_inline_latex(r"$p_\zeta(z)$");
        assert!(!zeta.contains('_'), "unexpected underscore in {zeta}");
        assert_eq!(zeta, "p₍ζ₎(z)");

        // Subscribable characters inside a mixed subscript still map cleanly.
        let mixed = replace_inline_latex(r"$x_{\xi 1}$");
        assert!(!mixed.contains('_'));
        assert_eq!(mixed, "x₍ξ ₁₎");
    }

    #[test]
    pub(super) fn operatorname_star_and_calligraphic_script_mappings() {
        let op_star = render_latex_expr(r"\operatorname*{argmax}_x f(x)");
        assert!(!op_star.contains('*'), "star leaked in {op_star}");
        assert_eq!(op_star, "argmaxₓ f(x)");

        let op_spaced = render_latex_expr(r"\operatorname{Var}X");
        assert_eq!(op_spaced, "Var X");

        let cal = render_latex_expr(r"\mathcal{F}");
        assert_eq!(cal, "ℱ");

        let scr = render_latex_expr(r"\mathscr{A}");
        assert_eq!(scr, "𝒜");
    }

    #[test]
    pub(super) fn push_safe_math_escapes_commonmark_metacharacters() {
        let mut out = String::new();
        push_safe_math(&mut out, "a*b_c <x> [y] ~z `w`\nnext");
        assert_eq!(out, r"a\*b\_c \<x\> \[y\] \~z \`w\` next");
    }

    #[test]
    pub(super) fn looks_like_math_accepts_longer_identifiers() {
        assert!(looks_like_math("Var"));
        assert!(looks_like_math("Cov"));
        assert!(looks_like_math("Exp"));
        assert!(looks_like_math("Bias"));
        assert!(looks_like_math("argmax"));
        assert!(looks_like_math("1"));
        assert!(looks_like_math("8"));
        assert!(looks_like_math("50"));
        assert!(looks_like_math("1, 2, 3"));
        assert!(!looks_like_math("19.99"));
        assert!(!looks_like_math("1,000"));
    }

    #[test]
    pub(super) fn renders_closed_single_integer_inline_math() {
        let s = "Игорь бросает правильный **8-гранный кубик** (грани от $1$ до $8$), пока не выпадет число **не больше $5$**. Лена даст Игорю 50 рублей, если на этом же последнем броске выпадет число **не меньше $2$**.";
        assert_eq!(
            replace_inline_latex(s),
            "Игорь бросает правильный **8-гранный кубик** (грани от 1 до 8), пока не выпадет число **не больше 5**. Лена даст Игорю 50 рублей, если на этом же последнем броске выпадет число **не меньше 2**."
        );
        assert_eq!(
            replace_inline_latex("в каждом вопросе 3 варианта ответа ($1, 2, 3$)"),
            "в каждом вопросе 3 варианта ответа (1, 2, 3)"
        );
    }

    #[test]
    pub(super) fn renders_bayes_mid_and_decimal_comma_inline_math() {
        assert_eq!(
            replace_inline_latex(r"Берём ветку 2-го станка ($0{,}04$) и делим на весь брак ($0{,}07$):"),
            "Берём ветку 2-го станка (0,04) и делим на весь брак (0,07):"
        );
        assert_eq!(
            replace_inline_latex(r"найти $P(H_2 \mid A)$ и $P(H_1 \mid A^c)$"),
            "найти P(H₂ | A) и P(H₁ | Aᶜ)"
        );
        assert_eq!(
            replace_inline_latex(r"вероятностью **$0{,}9$**, а у здорового — **$0{,}1$**."),
            "вероятностью **0,9**, а у здорового — **0,1**."
        );
        assert_eq!(
            replace_inline_latex(r"Цена $10 или от $19.99 до $49.99."),
            "Цена $10 или от $19.99 до $49.99."
        );
    }
}
