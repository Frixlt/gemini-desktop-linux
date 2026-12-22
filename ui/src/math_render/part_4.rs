#![allow(unused_imports)]
use super::*;

use crate::selectable_text::selectable_text;
use iced::font::{Family, Style, Weight};
use iced::widget::{column, container, row, scrollable, space};
use iced::{Alignment, Background, Color, Element, Fill, Font, Length, Padding};


pub(super) fn parse_command(chars: &[char], pos: &mut usize) -> Option<MathNode> {
    *pos += 1; // skip '\'
    if *pos >= chars.len() {
        return None;
    }
    let first = chars[*pos];
    if !first.is_ascii_alphabetic() {
        *pos += 1;
        return match first {
            '\\' => {
                // Опциональный аргумент переноса `\\[4pt]`
                skip_ws(chars, pos);
                if *pos < chars.len() && chars[*pos] == '[' {
                    while *pos < chars.len() && chars[*pos] != ']' {
                        *pos += 1;
                    }
                    if *pos < chars.len() {
                        *pos += 1;
                    }
                }
                Some(MathNode::LineBreak)
            }
            ',' | ':' => Some(MathNode::Space(0.22)),
            ';' | ' ' => Some(MathNode::Space(0.35)),
            '!' => None,
            '{' | '}' | '%' | '$' | '#' | '_' | '&' => Some(MathNode::Text(first.to_string())),
            '|' => Some(MathNode::Text("‖".to_string())),
            _ => Some(MathNode::Text(first.to_string())),
        };
    }

    let mut cmd = String::new();
    while *pos < chars.len() && chars[*pos].is_ascii_alphabetic() {
        cmd.push(chars[*pos]);
        *pos += 1;
    }

    match cmd.as_str() {
        "frac" | "dfrac" | "tfrac" | "cfrac" => {
            let num = parse_arg(chars, pos);
            let den = parse_arg(chars, pos);
            Some(MathNode::Frac { num, den })
        }
        "binom" | "dbinom" | "tbinom" => {
            let top = parse_arg(chars, pos);
            let bot = parse_arg(chars, pos);
            Some(MathNode::Matrix {
                open: "(".into(),
                close: ")".into(),
                rows: vec![vec![top], vec![bot]],
            })
        }
        "sqrt" => {
            skip_ws(chars, pos);
            let index = if *pos < chars.len() && chars[*pos] == '[' {
                *pos += 1;
                Some(parse_seq(chars, pos, Some(']')))
            } else {
                None
            };
            let body = parse_arg(chars, pos);
            Some(MathNode::Sqrt { index, body })
        }
        "left" => {
            let open = parse_delim_token(chars, pos);
            let inner = parse_seq(chars, pos, None);
            let close = if peek_cmd(chars, *pos, "right") {
                *pos += 6; // skip "\right"
                parse_delim_token(chars, pos)
            } else {
                String::new()
            };
            Some(MathNode::Delim { open, inner, close })
        }
        "bigl" | "bigr" | "Bigl" | "Bigr" | "biggl" | "biggr" | "Biggl" | "Biggr" | "big"
        | "Big" | "bigg" | "Bigg" => {
            let d = parse_delim_token(chars, pos);
            (!d.is_empty()).then_some(MathNode::Text(d))
        }
        "begin" => {
            let env = parse_raw_group(chars, pos);
            parse_environment(chars, pos, &env)
        }
        "text" | "textrm" | "mathrm" | "mbox" | "hbox" => {
            let raw = parse_raw_group(chars, pos);
            Some(MathNode::Text(raw))
        }
        "operatorname" => {
            skip_ws(chars, pos);
            if *pos < chars.len() && chars[*pos] == '*' {
                *pos += 1;
            }
            let raw = parse_raw_group(chars, pos);
            let needs_thin_space = {
                let mut peek = *pos;
                skip_ws(chars, &mut peek);
                if peek < chars.len() {
                    let next = chars[peek];
                    next.is_alphanumeric() || next == '\\'
                } else {
                    false
                }
            };
            if needs_thin_space {
                Some(MathNode::Text(format!("{raw}\u{2009}")))
            } else {
                Some(MathNode::Text(raw))
            }
        }
        "textbf" | "mathbf" | "boldsymbol" | "bm" => {
            let raw = parse_raw_group(chars, pos);
            let rendered = if raw.contains('\\') || raw.contains('^') || raw.contains('_') {
                crate::latex::render_latex_expr(&raw)
            } else {
                raw
            };
            Some(MathNode::Bold(rendered))
        }
        "mathit" | "textit" => {
            let raw = parse_raw_group(chars, pos);
            let rendered = if raw.contains('\\') || raw.contains('^') || raw.contains('_') {
                crate::latex::render_latex_expr(&raw)
            } else {
                raw
            };
            Some(MathNode::Var(rendered))
        }
        "mathbb" => {
            let raw = parse_raw_group(chars, pos);
            Some(MathNode::Text(map_blackboard(&raw)))
        }
        "mathcal" | "mathscr" => {
            let raw = parse_raw_group(chars, pos);
            Some(MathNode::Var(map_calligraphic(&raw)))
        }
        "overline" | "bar" => Some(MathNode::Accent {
            mark: String::new(),
            overbar: true,
            body: parse_arg(chars, pos),
        }),
        "hat" | "widehat" => Some(MathNode::Accent {
            mark: "^".into(),
            overbar: false,
            body: parse_arg(chars, pos),
        }),
        "vec" => Some(MathNode::Accent {
            mark: "→".into(),
            overbar: false,
            body: parse_arg(chars, pos),
        }),
        "tilde" | "widetilde" => Some(MathNode::Accent {
            mark: "˜".into(),
            overbar: false,
            body: parse_arg(chars, pos),
        }),
        "dot" => Some(MathNode::Accent {
            mark: "˙".into(),
            overbar: false,
            body: parse_arg(chars, pos),
        }),
        "ddot" => Some(MathNode::Accent {
            mark: "¨".into(),
            overbar: false,
            body: parse_arg(chars, pos),
        }),
        "sum" => Some(MathNode::BigOp {
            sym: "∑".into(),
            stacked_limits: true,
            sup: None,
            sub: None,
        }),
        "prod" => Some(MathNode::BigOp {
            sym: "∏".into(),
            stacked_limits: true,
            sup: None,
            sub: None,
        }),
        "bigcup" => Some(MathNode::BigOp {
            sym: "⋃".into(),
            stacked_limits: true,
            sup: None,
            sub: None,
        }),
        "bigcap" => Some(MathNode::BigOp {
            sym: "⋂".into(),
            stacked_limits: true,
            sup: None,
            sub: None,
        }),
        "lim" | "limsup" | "liminf" => Some(MathNode::BigOp {
            sym: cmd,
            stacked_limits: true,
            sup: None,
            sub: None,
        }),
        "int" => Some(MathNode::BigOp {
            sym: "∫".into(),
            stacked_limits: false,
            sup: None,
            sub: None,
        }),
        "iint" => Some(MathNode::BigOp {
            sym: "∬".into(),
            stacked_limits: false,
            sup: None,
            sub: None,
        }),
        "iiint" => Some(MathNode::BigOp {
            sym: "∭".into(),
            stacked_limits: false,
            sup: None,
            sub: None,
        }),
        "oint" => Some(MathNode::BigOp {
            sym: "∮".into(),
            stacked_limits: false,
            sup: None,
            sub: None,
        }),
        "quad" => Some(MathNode::Space(1.0)),
        "qquad" => Some(MathNode::Space(1.8)),
        "enspace" => Some(MathNode::Space(0.5)),
        "thinspace" => Some(MathNode::Space(0.2)),
        "displaystyle" | "textstyle" | "scriptstyle" | "limits" | "nolimits" | "notag"
        | "nonumber" => None,
        "boxed" => {
            let inner = parse_arg(chars, pos);
            Some(MathNode::Delim {
                open: "[".into(),
                inner,
                close: "]".into(),
            })
        }
        // Функции (прямой шрифт + небольшой пробел справа)
        "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan"
        | "sinh" | "cosh" | "tanh" | "coth" | "ln" | "log" | "exp" | "det" | "max" | "min"
        | "sup" | "inf" | "gcd" | "deg" | "dim" | "ker" | "arg" | "hom" | "Pr" => {
            Some(MathNode::Text(format!("{cmd} ")))
        }
        "Re" => Some(MathNode::Text("Re ".into())),
        "Im" => Some(MathNode::Text("Im ".into())),
        // Операторы и стрелки
        "implies" | "Longrightarrow" => Some(MathNode::Op("⟹".into())),
        "impliedby" | "Longleftarrow" => Some(MathNode::Op("⟸".into())),
        "iff" | "Longleftrightarrow" => Some(MathNode::Op("⟺".into())),
        "Rightarrow" => Some(MathNode::Op("⇒".into())),
        "Leftarrow" => Some(MathNode::Op("⇐".into())),
        "Leftrightarrow" => Some(MathNode::Op("⇔".into())),
        "longrightarrow" => Some(MathNode::Op("⟶".into())),
        "longleftarrow" => Some(MathNode::Op("⟵".into())),
        "longleftrightarrow" => Some(MathNode::Op("⟷".into())),
        "to" | "rightarrow" => Some(MathNode::Op("→".into())),
        "leftarrow" | "gets" => Some(MathNode::Op("←".into())),
        "leftrightarrow" => Some(MathNode::Op("↔".into())),
        "mapsto" => Some(MathNode::Op("↦".into())),
        "uparrow" => Some(MathNode::Op("↑".into())),
        "downarrow" => Some(MathNode::Op("↓".into())),
        "cdot" => Some(MathNode::Op("·".into())),
        "times" => Some(MathNode::Op("×".into())),
        "div" => Some(MathNode::Op("÷".into())),
        "pm" => Some(MathNode::Op("±".into())),
        "mp" => Some(MathNode::Op("∓".into())),
        "circ" => Some(MathNode::Op("∘".into())),
        "le" | "leq" | "leqslant" => Some(MathNode::Op("≤".into())),
        "ge" | "geq" | "geqslant" => Some(MathNode::Op("≥".into())),
        "ne" | "neq" => Some(MathNode::Op("≠".into())),
        "approx" => Some(MathNode::Op("≈".into())),
        "equiv" => Some(MathNode::Op("≡".into())),
        "asymp" => Some(MathNode::Op("≍".into())),
        "sim" => Some(MathNode::Op("∼".into())),
        "simeq" => Some(MathNode::Op("≃".into())),
        "cong" => Some(MathNode::Op("≅".into())),
        "propto" => Some(MathNode::Op("∝".into())),
        "ll" => Some(MathNode::Op("≪".into())),
        "gg" => Some(MathNode::Op("≫".into())),
        "mid" => Some(MathNode::Op("|".into())),
        "nmid" => Some(MathNode::Op("∤".into())),
        "vert" | "lvert" | "rvert" => Some(MathNode::Text("|".into())),
        "Vert" | "lVert" | "rVert" => Some(MathNode::Text("‖".into())),
        "colon" => Some(MathNode::Text(":".into())),
        "oplus" => Some(MathNode::Op("⊕".into())),
        "otimes" => Some(MathNode::Op("⊗".into())),
        "therefore" => Some(MathNode::Op("∴".into())),
        "because" => Some(MathNode::Op("∵".into())),
        "in" => Some(MathNode::Op("∈".into())),
        "notin" => Some(MathNode::Op("∉".into())),
        "subset" => Some(MathNode::Op("⊂".into())),
        "subseteq" => Some(MathNode::Op("⊆".into())),
        "supset" => Some(MathNode::Op("⊃".into())),
        "supseteq" => Some(MathNode::Op("⊇".into())),
        "cup" => Some(MathNode::Op("∪".into())),
        "cap" => Some(MathNode::Op("∩".into())),
        "setminus" => Some(MathNode::Op("∖".into())),
        "land" | "wedge" => Some(MathNode::Op("∧".into())),
        "lor" | "vee" => Some(MathNode::Op("∨".into())),
        "perp" => Some(MathNode::Op("⊥".into())),
        "parallel" => Some(MathNode::Op("∥".into())),
        // Символы и греческий алфавит
        "alpha" => Some(MathNode::Var("α".into())),
        "beta" => Some(MathNode::Var("β".into())),
        "gamma" => Some(MathNode::Var("γ".into())),
        "delta" => Some(MathNode::Var("δ".into())),
        "epsilon" => Some(MathNode::Var("ϵ".into())),
        "varepsilon" => Some(MathNode::Var("ε".into())),
        "zeta" => Some(MathNode::Var("ζ".into())),
        "eta" => Some(MathNode::Var("η".into())),
        "theta" => Some(MathNode::Var("θ".into())),
        "vartheta" => Some(MathNode::Var("ϑ".into())),
        "iota" => Some(MathNode::Var("ι".into())),
        "kappa" => Some(MathNode::Var("κ".into())),
        "lambda" => Some(MathNode::Var("λ".into())),
        "mu" => Some(MathNode::Var("μ".into())),
        "nu" => Some(MathNode::Var("ν".into())),
        "xi" => Some(MathNode::Var("ξ".into())),
        "pi" => Some(MathNode::Var("π".into())),
        "varpi" => Some(MathNode::Var("ϖ".into())),
        "rho" => Some(MathNode::Var("ρ".into())),
        "varrho" => Some(MathNode::Var("ϱ".into())),
        "sigma" => Some(MathNode::Var("σ".into())),
        "tau" => Some(MathNode::Var("τ".into())),
        "upsilon" => Some(MathNode::Var("υ".into())),
        "phi" => Some(MathNode::Var("ϕ".into())),
        "varphi" => Some(MathNode::Var("φ".into())),
        "chi" => Some(MathNode::Var("χ".into())),
        "psi" => Some(MathNode::Var("ψ".into())),
        "omega" => Some(MathNode::Var("ω".into())),
        "Gamma" => Some(MathNode::Text("Γ".into())),
        "Delta" => Some(MathNode::Text("Δ".into())),
        "Theta" => Some(MathNode::Text("Θ".into())),
        "Lambda" => Some(MathNode::Text("Λ".into())),
        "Xi" => Some(MathNode::Text("Ξ".into())),
        "Pi" => Some(MathNode::Text("Π".into())),
        "Sigma" => Some(MathNode::Text("Σ".into())),
        "Upsilon" => Some(MathNode::Text("Υ".into())),
        "Phi" => Some(MathNode::Text("Φ".into())),
        "Psi" => Some(MathNode::Text("Ψ".into())),
        "Omega" => Some(MathNode::Text("Ω".into())),
        "infty" => Some(MathNode::Text("∞".into())),
        "partial" => Some(MathNode::Text("∂".into())),
        "nabla" => Some(MathNode::Text("∇".into())),
        "forall" => Some(MathNode::Text("∀".into())),
        "exists" => Some(MathNode::Text("∃".into())),
        "emptyset" | "varnothing" => Some(MathNode::Text("∅".into())),
        "neg" | "lnot" => Some(MathNode::Text("¬".into())),
        "angle" => Some(MathNode::Text("∠".into())),
        "degree" => Some(MathNode::Text("°".into())),
        "prime" => Some(MathNode::Text("′".into())),
        "ldots" | "dots" => Some(MathNode::Text("…".into())),
        "cdots" => Some(MathNode::Text("⋯".into())),
        "vdots" => Some(MathNode::Text("⋮".into())),
        "ddots" => Some(MathNode::Text("⋱".into())),
        "langle" => Some(MathNode::Text("⟨".into())),
        "rangle" => Some(MathNode::Text("⟩".into())),
        "lfloor" => Some(MathNode::Text("⌊".into())),
        "rfloor" => Some(MathNode::Text("⌋".into())),
        "lceil" => Some(MathNode::Text("⌈".into())),
        "rceil" => Some(MathNode::Text("⌉".into())),
        "ell" => Some(MathNode::Var("ℓ".into())),
        "hbar" => Some(MathNode::Var("ℏ".into())),
        _ => Some(MathNode::Text(cmd)),
    }
}
pub(super) fn parse_environment(chars: &[char], pos: &mut usize, env: &str) -> Option<MathNode> {
    // Для `\begin{array}{cc}` пропускаем спецификацию столбцов `{...}`
    if env == "array" {
        let _ = parse_raw_group(chars, pos);
    }
    let mut rows: Vec<Vec<Vec<MathNode>>> = vec![vec![Vec::new()]];
    while *pos < chars.len() {
        if peek_cmd(chars, *pos, "end") {
            *pos += 4; // skip "\end"
            let _ = parse_raw_group(chars, pos);
            break;
        }
        let ch = chars[*pos];
        if ch.is_whitespace() {
            *pos += 1;
            continue;
        }
        if ch == '&' {
            *pos += 1;
            if let Some(r) = rows.last_mut() {
                r.push(Vec::new());
            }
            continue;
        }
        if ch == '\\' && *pos + 1 < chars.len() && chars[*pos + 1] == '\\' {
            *pos += 2;
            skip_ws(chars, pos);
            if *pos < chars.len() && chars[*pos] == '[' {
                while *pos < chars.len() && chars[*pos] != ']' {
                    *pos += 1;
                }
                if *pos < chars.len() {
                    *pos += 1;
                }
            }
            rows.push(vec![Vec::new()]);
            continue;
        }
        if ch == '^' || ch == '_' {
            let is_sup = ch == '^';
            *pos += 1;
            let arg = parse_arg(chars, pos);
            if let Some(cell) = rows.last_mut().and_then(|r| r.last_mut()) {
                attach_script(cell, is_sup, arg);
            }
            continue;
        }
        let prev_ref: &[MathNode] = rows
            .last()
            .and_then(|r| r.last())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if let Some(atom) = parse_atom(chars, pos, prev_ref)
            && let Some(cell) = rows.last_mut().and_then(|r| r.last_mut())
        {
            cell.push(atom);
        }
    }
    rows.retain(|r| r.iter().any(|c| !c.is_empty()));

    let (open, close) = match env {
        "cases" | "dcases" => ("{".into(), String::new()),
        "pmatrix" => ("(".into(), ")".into()),
        "bmatrix" => ("[".into(), "]".into()),
        "Bmatrix" => ("{".into(), "}".into()),
        "vmatrix" => ("|".into(), "|".into()),
        "Vmatrix" => ("‖".into(), "‖".into()),
        _ => (String::new(), String::new()),
    };

    Some(MathNode::Matrix { open, close, rows })
}
pub(super) fn map_blackboard(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'R' => 'ℝ',
            'C' => 'ℂ',
            'Z' => 'ℤ',
            'N' => 'ℕ',
            'Q' => 'ℚ',
            'P' => 'ℙ',
            'E' => '𝔼',
            'H' => 'ℍ',
            'I' => '𝕀',
            'F' => '𝔽',
            'A' => '𝔸',
            'D' => '𝔻',
            'V' => '𝕍',
            '1' => '𝟙',
            _ => c,
        })
        .collect()
}
