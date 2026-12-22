#![allow(unused_imports)]
use super::*;

/// Конвертирует LaTeX-выражение (без внешних `$` / `$$`) в читаемый Unicode.
pub(super) fn parse_command(chars: &[char], pos: &mut usize, out: &mut String) {
    if *pos >= chars.len() {
        return;
    }
    let first = chars[*pos];
    if !first.is_ascii_alphabetic() {
        *pos += 1;
        match first {
            ',' | ';' | ':' => out.push(' '),
            '!' => {}
            ' ' => out.push(' '),
            '{' => out.push('{'),
            '}' => out.push('}'),
            '|' => out.push('‖'),
            '\\' => out.push('\n'),
            '%' => out.push('%'),
            '$' => out.push('$'),
            '_' => out.push('_'),
            '&' => out.push('&'),
            '#' => out.push('#'),
            _ => out.push(first),
        }
        return;
    }

    let start = *pos;
    while *pos < chars.len() && chars[*pos].is_ascii_alphabetic() {
        *pos += 1;
    }
    let cmd: String = chars[start..*pos].iter().collect();

    match cmd.as_str() {
        "frac" | "dfrac" | "tfrac" | "cfrac" => {
            let num = parse_atom(chars, pos);
            let den = parse_atom(chars, pos);
            format_fraction(out, &num, &den);
        }
        "binom" | "dbinom" | "tbinom" => {
            let n = parse_atom(chars, pos);
            let k = parse_atom(chars, pos);
            out.push_str(&format!("C({}, {})", n.trim(), k.trim()));
        }
        "sqrt" => {
            skip_spaces(chars, pos);
            let mut root_deg = None;
            if *pos < chars.len() && chars[*pos] == '[' {
                *pos += 1;
                let deg = parse_sequence(chars, pos, Some(']'));
                root_deg = Some(deg);
            }
            let inner = parse_atom(chars, pos);
            if let Some(deg) = root_deg {
                push_superscript(out, &deg);
            }
            out.push('√');
            let trimmed = inner.trim();
            if trimmed.chars().count() == 1 {
                out.push_str(trimmed);
            } else {
                out.push('(');
                out.push_str(trimmed);
                out.push(')');
            }
        }
        "text" | "textrm" | "mathrm" | "mathbf" | "mathit" | "mathsf" | "mathtt"
        | "textbf" | "textit" | "mbox" | "hbox" | "boldsymbol" | "bm" | "boxed" => {
            let inner = parse_atom(chars, pos);
            out.push_str(&inner);
        }
        "operatorname" => {
            skip_spaces(chars, pos);
            if *pos < chars.len() && chars[*pos] == '*' {
                *pos += 1;
            }
            let inner = parse_atom(chars, pos);
            out.push_str(&inner);
            if *pos < chars.len() && chars[*pos].is_alphanumeric() {
                out.push(' ');
            }
        }
        "mathcal" | "mathscr" => {
            let inner = parse_atom(chars, pos);
            for ch in inner.chars() {
                out.push(map_calligraphic_char(ch));
            }
        }
        "mathbb" => {
            let inner = parse_atom(chars, pos);
            for ch in inner.chars() {
                out.push(match ch {
                    'R' => 'ℝ',
                    'N' => 'ℕ',
                    'Z' => 'ℤ',
                    'Q' => 'ℚ',
                    'C' => 'ℂ',
                    'H' => 'ℍ',
                    'P' => 'ℙ',
                    'E' => '𝔼',
                    'I' => '𝕀',
                    'F' => '𝔽',
                    'A' => '𝔸',
                    'D' => '𝔻',
                    'V' => '𝕍',
                    '1' => '𝟙',
                    other => other,
                });
            }
        }
        "hat" | "widehat" => {
            let inner = parse_atom(chars, pos);
            out.push_str(&inner);
            out.push('\u{0302}');
        }
        "bar" | "overline" => {
            let inner = parse_atom(chars, pos);
            out.push_str(&inner);
            out.push('\u{0304}');
        }
        "vec" => {
            let inner = parse_atom(chars, pos);
            out.push_str(&inner);
            out.push('\u{20D7}');
        }
        "dot" => {
            let inner = parse_atom(chars, pos);
            out.push_str(&inner);
            out.push('\u{0307}');
        }
        "ddot" => {
            let inner = parse_atom(chars, pos);
            out.push_str(&inner);
            out.push('\u{0308}');
        }
        "tilde" | "widetilde" => {
            let inner = parse_atom(chars, pos);
            out.push_str(&inner);
            out.push('\u{0303}');
        }
        "left" | "right" | "big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "Bigl" | "Bigr"
        | "biggl" | "biggr" | "Biggl" | "Biggr" => {
            skip_spaces(chars, pos);
            if *pos < chars.len() && chars[*pos] == '.' {
                *pos += 1; // невидимая скобка `\left.` / `\right.`
            }
        }
        "displaystyle" | "textstyle" | "scriptstyle" | "limits" | "nolimits" | "notag"
        | "nonumber" => {}
        "qquad" => out.push_str("    "),
        "quad" => out.push_str("  "),
        "enspace" | "thinspace" => out.push(' '),
        "hspace" => {
            let _ = parse_atom(chars, pos);
            out.push(' ');
        }
        "begin" | "end" => {
            let _ = parse_atom(chars, pos);
        }
        // Стрелки и логика
        "implies" | "Longrightarrow" => push_spaced_op(out, "⇒"),
        "impliedby" | "Longleftarrow" => push_spaced_op(out, "⇐"),
        "iff" | "Longleftrightarrow" => push_spaced_op(out, "⇔"),
        "longrightarrow" => push_spaced_op(out, "⟶"),
        "longleftarrow" => push_spaced_op(out, "⟵"),
        "longleftrightarrow" => push_spaced_op(out, "⟷"),
        "rightarrow" | "to" => push_spaced_op(out, "→"),
        "leftarrow" | "gets" => push_spaced_op(out, "←"),
        "leftrightarrow" => push_spaced_op(out, "↔"),
        "Rightarrow" => push_spaced_op(out, "⇒"),
        "Leftarrow" => push_spaced_op(out, "⇐"),
        "Leftrightarrow" => push_spaced_op(out, "⇔"),
        "mapsto" => push_spaced_op(out, "↦"),
        "uparrow" => out.push('↑'),
        "downarrow" => out.push('↓'),
        // Операторы и отношения
        "cdot" => out.push('·'),
        "cdots" => out.push('⋯'),
        "ldots" | "dots" => out.push('…'),
        "times" => out.push('×'),
        "div" => out.push('÷'),
        "pm" => out.push('±'),
        "mp" => out.push('∓'),
        "leq" | "le" | "leqslant" => out.push('≤'),
        "geq" | "ge" | "geqslant" => out.push('≥'),
        "neq" | "ne" => out.push('≠'),
        "approx" => out.push('≈'),
        "equiv" => out.push('≡'),
        "asymp" => out.push('≍'),
        "sim" => out.push('∼'),
        "simeq" => out.push('≃'),
        "cong" => out.push('≅'),
        "propto" => out.push('∝'),
        "mid" => push_spaced_op(out, "|"),
        "nmid" => push_spaced_op(out, "∤"),
        "vert" | "lvert" | "rvert" => out.push('|'),
        "Vert" | "lVert" | "rVert" => out.push('‖'),
        "setminus" => push_spaced_op(out, "∖"),
        "colon" => out.push(':'),
        "ell" => out.push('ℓ'),
        "hbar" => out.push('ℏ'),
        "ll" => out.push('≪'),
        "gg" => out.push('≫'),
        "infty" => out.push('∞'),
        "partial" => out.push('∂'),
        "nabla" => out.push('∇'),
        "sum" => out.push('∑'),
        "prod" => out.push('∏'),
        "int" => out.push('∫'),
        "iint" => out.push('∬'),
        "iiint" => out.push('∭'),
        "oint" => out.push('∮'),
        "forall" => out.push('∀'),
        "exists" => out.push('∃'),
        "nexists" => out.push('∄'),
        "in" => out.push('∈'),
        "notin" => out.push('∉'),
        "ni" => out.push('∋'),
        "subset" => out.push('⊂'),
        "subseteq" => out.push('⊆'),
        "supset" => out.push('⊃'),
        "supseteq" => out.push('⊇'),
        "cup" => out.push('∪'),
        "cap" => out.push('∩'),
        "bigcup" => out.push('⋃'),
        "bigcap" => out.push('⋂'),
        "emptyset" | "varnothing" => out.push('∅'),
        "neg" | "lnot" => out.push('¬'),
        "land" | "wedge" => out.push('∧'),
        "lor" | "vee" => out.push('∨'),
        "oplus" => out.push('⊕'),
        "otimes" => out.push('⊗'),
        "circ" => out.push('∘'),
        "bullet" => out.push('•'),
        "star" => out.push('⋆'),
        "ast" => out.push('∗'),
        "dagger" => out.push('†'),
        "ddagger" => out.push('‡'),
        "top" => out.push('⊤'),
        "bot" => out.push('⊥'),
        "models" => out.push('⊨'),
        "vdash" => out.push('⊢'),
        "aleph" => out.push('ℵ'),
        "Re" => out.push_str("Re"),
        "Im" => out.push_str("Im"),
        "vdots" => out.push('⋮'),
        "ddots" => out.push('⋱'),
        "angle" => out.push('∠'),
        "perp" => out.push('⊥'),
        "parallel" => out.push('∥'),
        "triangle" => out.push('△'),
        "prime" => out.push('′'),
        "degree" => out.push('°'),
        "therefore" => out.push('∴'),
        "because" => out.push('∵'),
        "langle" => out.push('⟨'),
        "rangle" => out.push('⟩'),
        "lfloor" => out.push('⌊'),
        "rfloor" => out.push('⌋'),
        "lceil" => out.push('⌈'),
        "rceil" => out.push('⌉'),
        // Греческие строчные
        "alpha" => out.push('α'),
        "beta" => out.push('β'),
        "gamma" => out.push('γ'),
        "delta" => out.push('δ'),
        "epsilon" | "varepsilon" => out.push('ε'),
        "zeta" => out.push('ζ'),
        "eta" => out.push('η'),
        "theta" | "vartheta" => out.push('θ'),
        "iota" => out.push('ι'),
        "kappa" => out.push('κ'),
        "lambda" => out.push('λ'),
        "mu" => out.push('μ'),
        "nu" => out.push('ν'),
        "xi" => out.push('ξ'),
        "pi" | "varpi" => out.push('π'),
        "rho" | "varrho" => out.push('ρ'),
        "sigma" | "varsigma" => out.push('σ'),
        "tau" => out.push('τ'),
        "upsilon" => out.push('υ'),
        "phi" | "varphi" => out.push('φ'),
        "chi" => out.push('χ'),
        "psi" => out.push('ψ'),
        "omega" => out.push('ω'),
        // Греческие прописные
        "Gamma" => out.push('Γ'),
        "Delta" => out.push('Δ'),
        "Theta" => out.push('Θ'),
        "Lambda" => out.push('Λ'),
        "Xi" => out.push('Ξ'),
        "Pi" => out.push('Π'),
        "Sigma" => out.push('Σ'),
        "Upsilon" => out.push('Υ'),
        "Phi" => out.push('Φ'),
        "Psi" => out.push('Ψ'),
        "Omega" => out.push('Ω'),
        // Стандартные математические функции
        "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan"
        | "sinh" | "cosh" | "tanh" | "coth" | "ln" | "log" | "exp" | "lim" | "limsup"
        | "liminf" | "max" | "min" | "sup" | "inf" | "det" | "dim" | "ker" | "gcd" | "arg"
        | "deg" | "hom" | "Pr" | "mod" | "bmod" | "pmod" => {
            out.push_str(&cmd);
        }
        _ => {
            // Неизвестная команда — выводим имя без слеша, чтобы не засорять текст
            out.push_str(&cmd);
        }
    }
}
pub(super) fn format_fraction(out: &mut String, num: &str, den: &str) {
    let n = num.trim();
    let d = den.trim();
    // Простые Unicode-дроби
    match (n, d) {
        ("1", "2") => {
            out.push('½');
            return;
        }
        ("1", "3") => {
            out.push('⅓');
            return;
        }
        ("2", "3") => {
            out.push('⅔');
            return;
        }
        ("1", "4") => {
            out.push('¼');
            return;
        }
        ("3", "4") => {
            out.push('¾');
            return;
        }
        _ => {}
    }

    let wrap_num = needs_parens_in_frac(n, false);
    let wrap_den = needs_parens_in_frac(d, true);

    if wrap_num {
        out.push('(');
        out.push_str(n);
        out.push(')');
    } else {
        out.push_str(n);
    }
    out.push('/');
    if wrap_den {
        out.push('(');
        out.push_str(d);
        out.push(')');
    } else {
        out.push_str(d);
    }
}
pub(super) fn needs_parens_in_frac(s: &str, is_den: bool) -> bool {
    if s.is_empty() {
        return false;
    }
    // Уже обёрнуто во внешние скобки `(a + b)`
    if is_wrapped_in_matching_parens(s) {
        return false;
    }
    let mut depth = 0i32;
    let chars: Vec<char> = s.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        match ch {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '+' | '-' if depth == 0 && idx > 0 => return true,
            '/' | '·' | '×' if depth == 0 && is_den => return true,
            ' ' if depth == 0 => return true,
            _ => {}
        }
    }
    // В знаменателе произведение вроде `u(u+1)` или `2x` требует скобок
    if is_den && chars.len() > 1 {
        let simple_ident = chars
            .iter()
            .all(|c| c.is_alphanumeric() || is_super_or_sub(*c) || *c == '′');
        let all_digits = chars.iter().all(|c| c.is_ascii_digit());
        if !all_digits && (!simple_ident || (chars[0].is_ascii_digit() && chars.iter().any(|c| c.is_alphabetic()))) {
            return true;
        }
    }
    false
}
pub(super) fn is_wrapped_in_matching_parens(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() < 2 || chars[0] != '(' || chars[chars.len() - 1] != ')' {
        return false;
    }
    let mut depth = 0i32;
    for (idx, &ch) in chars.iter().enumerate() {
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 && idx < chars.len() - 1 {
                return false;
            }
        }
    }
    depth == 0
}
pub(super) fn is_super_or_sub(c: char) -> bool {
    matches!(
        c,
        '⁰'..='⁹' | '₀'..='₉' | '⁺' | '⁻' | '⁼' | '⁽' | '⁾' | '₊' | '₋' | '₌' | '₍' | '₎' | 'ⁿ'
    )
}
