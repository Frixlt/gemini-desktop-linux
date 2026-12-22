#![allow(unused_imports)]
//! 2D-рендерер формул LaTeX (KaTeX-подобная типографика на нативных виджетах iced):
//! двухэтажные дроби `\frac`, верхние/нижние индексы, корни `\sqrt`, большие операторы
//! (`\sum`, `\int`, `\lim`), матрицы / `cases` / `aligned`, курсивные переменные serif.

use crate::selectable_text::selectable_text;
use iced::font::{Family, Style, Weight};
use iced::widget::{column, container, row, scrollable, space};
use iced::{Alignment, Background, Color, Element, Fill, Font, Length, Padding};


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;
mod part_3;
#[allow(unused_imports)]
pub use part_3::*;
mod part_4;
#[allow(unused_imports)]
pub use part_4::*;
mod part_5;
#[allow(unused_imports)]
pub use part_5::*;

pub(super) fn math_text<'a, M: 'a>(s: String, size: f32, font: Font, color: Color) -> Element<'a, M> {
    selectable_text(s)
        .size(size)
        .font(font)
        .color(color)
        .into()
}
pub(super) fn font_math_regular() -> Font {
    Font {
        family: Family::Serif,
        weight: Weight::Normal,
        style: Style::Normal,
        ..Font::DEFAULT
    }
}
pub(super) fn font_math_italic() -> Font {
    Font {
        family: Family::Serif,
        weight: Weight::Normal,
        style: Style::Italic,
        ..Font::DEFAULT
    }
}
pub(super) fn font_math_bold() -> Font {
    Font {
        family: Family::Serif,
        weight: Weight::Bold,
        style: Style::Normal,
        ..Font::DEFAULT
    }
}
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MathNode {
    /// Прямой текст (цифры, скобки, знаки препинания, названия функций sin/cos/lim, \text{...}).
    Text(String),
    /// Курсивная переменная (латинские буквы, строчные греческие).
    Var(String),
    /// Жирный текст (\mathbf, \textbf, \boldsymbol).
    Bold(String),
    /// Бинарный или реляционный оператор с боковыми отступами (`+`, `−`, `=`, `⟹`, …).
    Op(String),
    /// Горизонтальный пробел в долях от `font_size`.
    Space(f32),
    /// Двухэтажная дробь `\frac{num}{den}`.
    Frac {
        num: Vec<MathNode>,
        den: Vec<MathNode>,
    },
    /// Индексы `base^{sup}_{sub}`.
    Script {
        base: Box<MathNode>,
        sup: Option<Vec<MathNode>>,
        sub: Option<Vec<MathNode>>,
    },
    /// Квадратный или n-й корень `\sqrt[n]{body}`.
    Sqrt {
        index: Option<Vec<MathNode>>,
        body: Vec<MathNode>,
    },
    /// Большой оператор (`\sum`, `\prod`, `\int`, `\lim`) с пределами.
    BigOp {
        sym: String,
        stacked_limits: bool,
        sup: Option<Vec<MathNode>>,
        sub: Option<Vec<MathNode>>,
    },
    /// Масштабируемые скобки `\left( ... \right)`.
    Delim {
        open: String,
        inner: Vec<MathNode>,
        close: String,
    },
    /// Надстрочный акцент (`\overline`, `\bar`, `\hat`, `\vec`, `\tilde`, `\dot`, `\ddot`).
    Accent {
        mark: String,
        overbar: bool,
        body: Vec<MathNode>,
    },
    /// Матрица / система уравнений (`cases`, `pmatrix`, `bmatrix`, `vmatrix`, `aligned`).
    Matrix {
        open: String,
        close: String,
        rows: Vec<Vec<Vec<MathNode>>>,
    },
    /// Перенос строки `\\`.
    LineBreak,
}
/// Разбирает LaTeX-формулу (без внешних `$$` / `\[...\]`) в 2D-дерево `MathNode`.
pub(crate) fn parse_math(src: &str) -> Vec<MathNode> {
    let chars: Vec<char> = src.trim().chars().collect();
    let mut pos = 0usize;
    parse_seq(&chars, &mut pos, None)
}
/// Рендерит блочную формулу LaTeX (центрированную, без тяжёлой рамки, с горизонтальным скроллом при переполнении).
#[allow(dead_code)]
pub(crate) fn render_math_block<'a, M: 'a>(
    src: &str,
    text_color: Color,
    base_size: f32,
) -> Element<'a, M> {
    let nodes = parse_math(src);
    render_math_nodes(&nodes, src, text_color, base_size)
}
/// Рендерит уже разобранный AST блочной формулы LaTeX (без повторного парсинга на каждом кадре).
pub(crate) fn render_math_nodes<'a, M: 'a>(
    nodes: &[MathNode],
    fallback_src: &str,
    text_color: Color,
    base_size: f32,
) -> Element<'a, M> {
    let mut lines: Vec<Vec<&MathNode>> = vec![Vec::new()];
    for node in nodes {
        if matches!(node, MathNode::LineBreak) {
            lines.push(Vec::new());
        } else if let Some(last) = lines.last_mut() {
            last.push(node);
        }
    }
    lines.retain(|l| !l.is_empty());
    if lines.is_empty() {
        return container(math_text(
            fallback_src.trim().to_string(),
            base_size,
            font_math_regular(),
            text_color,
        ))
        .center_x(Fill)
        .padding([8, 12])
        .into();
    }

    let mut col = column![].spacing(10).align_x(Alignment::Center);
    for line_nodes in lines {
        let mut r = row![].align_y(Alignment::Center).spacing(0);
        for node in line_nodes {
            r = r.push(render_node(node, text_color, base_size));
        }
        col = col.push(r);
    }

    let centered = container(col)
        .width(Length::Shrink)
        .padding(Padding {
            top: 12.0,
            right: 12.0,
            bottom: 16.0,
            left: 12.0,
        });

    container(
        scrollable(centered)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(4).scroller_width(4),
            ))
            .width(Length::Shrink),
    )
    .center_x(Fill)
    .width(Fill)
    .into()
}
pub(super) fn render_seq<'a, M: 'a>(nodes: &[MathNode], color: Color, size: f32) -> Element<'a, M> {
    let mut r = row![].align_y(Alignment::Center).spacing(0);
    for node in nodes {
        r = r.push(render_node(node, color, size));
    }
    r.into()
}
pub(super) fn contains_tall(nodes: &[MathNode]) -> bool {
    nodes.iter().any(|n| match n {
        MathNode::Frac { .. } | MathNode::Matrix { .. } => true,
        MathNode::BigOp {
            stacked_limits: true,
            sup,
            sub,
            ..
        } => sup.is_some() || sub.is_some(),
        MathNode::Delim { inner, .. } => contains_tall(inner),
        MathNode::Sqrt { body, .. } | MathNode::Accent { body, .. } => contains_tall(body),
        MathNode::Script { base, sup, sub } => {
            contains_tall(std::slice::from_ref(base.as_ref()))
                || sup.as_deref().is_some_and(contains_tall)
                || sub.as_deref().is_some_and(contains_tall)
        }
        _ => false,
    })
}
pub(super) fn estimate_str_width(s: &str, size: f32) -> f32 {
    let mut w = 0.0f32;
    for ch in s.chars() {
        w += match ch {
            ' ' => size * 0.28,
            '\u{2009}' => size * 0.20,
            'i' | 'l' | '1' | '.' | ',' | ':' | ';' | '!' | '|' | '\'' | '′' | 'і' | 'ї' => {
                size * 0.34
            }
            '(' | ')' | '[' | ']' | '{' | '}' => size * 0.38,
            'm' | 'w' | 'M' | 'W' | '∑' | '∏' | '∫' | '∬' | '∭' | '∮' | '⟹' | '⟺' | '⟶'
            | '⟵' | '⟷' | '⇒' | '⇐' | '⇔' | '≈' | '≠' | '≤' | '≥' => size * 0.88,
            'ж' | 'ш' | 'щ' | 'ы' | 'ю' | 'ф' | 'м' | 'д' | 'Ж' | 'Ш' | 'Щ' | 'Ы' | 'Ю'
            | 'Ф' | 'М' | 'Д' | 'О' | 'П' | 'Н' | 'Т' => size * 0.86,
            'А'..='я' | 'Ё' | 'ё' => size * 0.66,
            'ℝ' | 'ℂ' | 'ℤ' | 'ℕ' | 'ℚ' | 'ℙ' | 'ℍ' | 'ℒ' | 'ℱ' | 'ℋ' | 'ℬ' | 'ℰ' | 'ℳ'
            | '𝒪' => size * 0.74,
            '\u{1D400}'..='\u{1D7FF}' => size * 0.78,
            '\u{1100}'..='\u{115F}'
            | '\u{2E80}'..='\u{A4CF}'
            | '\u{AC00}'..='\u{D7A3}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FF01}'..='\u{FF60}'
            | '\u{FFE0}'..='\u{FFE6}' => size * 1.0,
            _ => size * 0.56,
        };
    }
    w
}
pub(super) fn estimate_node_width(node: &MathNode, size: f32) -> f32 {
    match node {
        MathNode::Text(s) | MathNode::Var(s) | MathNode::Bold(s) => estimate_str_width(s, size),
        MathNode::Op(s) => estimate_str_width(s, size) + size * 0.56,
        MathNode::Space(em) => size * *em,
        MathNode::Frac { num, den } => {
            let sub_size = (size * 0.88).max(11.0);
            let wn = estimate_seq_width(num, sub_size);
            let wd = estimate_seq_width(den, sub_size);
            wn.max(wd) + 10.0
        }
        MathNode::Script { base, sup, sub } => {
            let sc_size = (size * 0.72).max(10.0);
            let wb = estimate_node_width(base, size);
            let wsup = sup
                .as_deref()
                .map(|v| estimate_seq_width(v, sc_size))
                .unwrap_or(0.0);
            let wsub = sub
                .as_deref()
                .map(|v| estimate_seq_width(v, sc_size))
                .unwrap_or(0.0);
            wb + wsup.max(wsub) + 1.0
        }
        MathNode::Sqrt { index, body } => {
            let wi = index
                .as_deref()
                .map(|v| estimate_seq_width(v, (size * 0.65).max(9.0)))
                .unwrap_or(0.0);
            wi + size * 0.62 + estimate_seq_width(body, size) + 6.0
        }
        MathNode::BigOp {
            sym,
            stacked_limits,
            sup,
            sub,
        } => {
            let sym_w = estimate_str_width(sym, size * 1.35);
            let lim_size = (size * 0.68).max(10.0);
            let wsup = sup
                .as_deref()
                .map(|v| estimate_seq_width(v, lim_size))
                .unwrap_or(0.0);
            let wsub = sub
                .as_deref()
                .map(|v| estimate_seq_width(v, lim_size))
                .unwrap_or(0.0);
            if *stacked_limits {
                sym_w.max(wsup).max(wsub) + 6.0
            } else {
                sym_w + wsup.max(wsub) + 4.0
            }
        }
        MathNode::Delim { open, inner, close } => {
            estimate_str_width(open, size)
                + estimate_seq_width(inner, size)
                + estimate_str_width(close, size)
                + 4.0
        }
        MathNode::Accent { body, .. } => estimate_seq_width(body, size) + 2.0,
        MathNode::Matrix { open, close, rows } => {
            let max_cols = rows.iter().map(Vec::len).max().unwrap_or(0);
            let mut total = estimate_str_width(open, size) + estimate_str_width(close, size) + 8.0;
            for c in 0..max_cols {
                let col_w = rows
                    .iter()
                    .filter_map(|r| r.get(c))
                    .map(|cell| estimate_seq_width(cell, size * 0.92))
                    .fold(0.0f32, f32::max);
                total += col_w + 14.0;
            }
            total
        }
        MathNode::LineBreak => 0.0,
    }
}
pub(super) fn estimate_seq_width(nodes: &[MathNode], size: f32) -> f32 {
    nodes.iter().map(|n| estimate_node_width(n, size)).sum()
}
