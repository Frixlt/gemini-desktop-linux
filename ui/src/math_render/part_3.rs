#![allow(unused_imports)]
use super::*;

use crate::selectable_text::selectable_text;
use iced::font::{Family, Style, Weight};
use iced::widget::{column, container, row, scrollable, space};
use iced::{Alignment, Background, Color, Element, Fill, Font, Length, Padding};


pub(super) fn skip_ws(chars: &[char], pos: &mut usize) {
    while *pos < chars.len() && chars[*pos].is_whitespace() {
        *pos += 1;
    }
}
pub(super) fn peek_cmd(chars: &[char], pos: usize, name: &str) -> bool {
    if pos >= chars.len() || chars[pos] != '\\' {
        return false;
    }
    let mut i = pos + 1;
    let mut cmd = String::new();
    while i < chars.len() && chars[i].is_ascii_alphabetic() {
        cmd.push(chars[i]);
        i += 1;
    }
    cmd == name
}
pub(super) fn is_unary_context(prev: &[MathNode]) -> bool {
    match prev.last() {
        None => true,
        Some(MathNode::Op(_)) | Some(MathNode::LineBreak) | Some(MathNode::Space(_)) => true,
        Some(MathNode::Text(s)) => {
            matches!(s.as_str(), "(" | "[" | "{" | "," | ";" | ":")
        }
        _ => false,
    }
}
pub(super) fn parse_atom(chars: &[char], pos: &mut usize, prev: &[MathNode]) -> Option<MathNode> {
    if *pos >= chars.len() {
        return None;
    }
    let ch = chars[*pos];
    match ch {
        '{' => {
            *pos += 1;
            // `{,}` is the standard LaTeX decimal comma without trailing space (e.g., `3{,}2`).
            if *pos + 1 < chars.len() && chars[*pos] == ',' && chars[*pos + 1] == '}' {
                *pos += 2;
                return Some(MathNode::Text(",".to_string()));
            }
            let inner = parse_seq(chars, pos, Some('}'));
            if inner.len() == 1 {
                inner.into_iter().next()
            } else {
                Some(MathNode::Delim {
                    open: String::new(),
                    inner,
                    close: String::new(),
                })
            }
        }
        '\\' => parse_command(chars, pos),
        '+' | '=' => {
            *pos += 1;
            Some(MathNode::Op(ch.to_string()))
        }
        '-' => {
            *pos += 1;
            if is_unary_context(prev) {
                Some(MathNode::Text("−".to_string()))
            } else {
                Some(MathNode::Op("−".to_string()))
            }
        }
        '<' | '>' => {
            *pos += 1;
            Some(MathNode::Op(ch.to_string()))
        }
        '\'' => {
            let mut primes = String::new();
            while *pos < chars.len() && chars[*pos] == '\'' {
                primes.push('′');
                *pos += 1;
            }
            Some(MathNode::Text(primes))
        }
        c if c.is_ascii_digit() => {
            let mut num = String::new();
            while *pos < chars.len() && (chars[*pos].is_ascii_digit() || chars[*pos] == '.') {
                num.push(chars[*pos]);
                *pos += 1;
            }
            Some(MathNode::Text(num))
        }
        c if c.is_ascii_alphabetic() => {
            *pos += 1;
            Some(MathNode::Var(c.to_string()))
        }
        ',' => {
            *pos += 1;
            Some(MathNode::Text(", ".to_string()))
        }
        ';' => {
            *pos += 1;
            Some(MathNode::Text("; ".to_string()))
        }
        c => {
            *pos += 1;
            Some(MathNode::Text(c.to_string()))
        }
    }
}
pub(super) fn parse_delim_token(chars: &[char], pos: &mut usize) -> String {
    skip_ws(chars, pos);
    if *pos >= chars.len() {
        return String::new();
    }
    if chars[*pos] == '\\' {
        *pos += 1;
        if *pos < chars.len() && !chars[*pos].is_ascii_alphabetic() {
            let c = chars[*pos];
            *pos += 1;
            return match c {
                '{' => "{".into(),
                '}' => "}".into(),
                '|' => "‖".into(),
                _ => c.to_string(),
            };
        }
        let mut cmd = String::new();
        while *pos < chars.len() && chars[*pos].is_ascii_alphabetic() {
            cmd.push(chars[*pos]);
            *pos += 1;
        }
        return match cmd.as_str() {
            "langle" => "⟨".into(),
            "rangle" => "⟩".into(),
            "lfloor" => "⌊".into(),
            "rfloor" => "⌋".into(),
            "lceil" => "⌈".into(),
            "rceil" => "⌉".into(),
            "lvert" | "rvert" | "vert" => "|".into(),
            "lVert" | "rVert" | "Vert" => "‖".into(),
            _ => String::new(),
        };
    }
    let c = chars[*pos];
    *pos += 1;
    if c == '.' {
        String::new()
    } else {
        c.to_string()
    }
}
