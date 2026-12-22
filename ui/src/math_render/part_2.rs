#![allow(unused_imports)]
use super::*;

use crate::selectable_text::selectable_text;
use iced::font::{Family, Style, Weight};
use iced::widget::{column, container, row, scrollable, space};
use iced::{Alignment, Background, Color, Element, Fill, Font, Length, Padding};


pub(super) fn render_node<'a, M: 'a>(node: &MathNode, color: Color, size: f32) -> Element<'a, M> {
    match node {
        MathNode::Text(s) => math_text(s.clone(), size, font_math_regular(), color),
        MathNode::Var(s) => math_text(s.clone(), size, font_math_italic(), color),
        MathNode::Bold(s) => math_text(s.clone(), size, font_math_bold(), color),
        MathNode::Op(s) => {
            let pad = (size * 0.28).round();
            container(math_text(s.clone(), size, font_math_regular(), color))
                .padding(Padding {
                    top: 0.0,
                    right: pad,
                    bottom: 0.0,
                    left: pad,
                })
                .into()
        }
        MathNode::Space(em) => space::horizontal()
            .width(Length::Fixed((size * *em).max(2.0)))
            .into(),
        MathNode::Frac { num, den } => {
            let sub_size = (size * 0.88).max(11.0);
            let wn = estimate_seq_width(num, sub_size);
            let wd = estimate_seq_width(den, sub_size);
            let bar_w = (wn.max(wd) + 10.0).max(16.0);
            let bar_color = Color::from_rgba(color.r, color.g, color.b, 0.85);
            let bar = container(space::horizontal())
                .width(Length::Fixed(bar_w))
                .height(Length::Fixed(1.1))
                .style(move |_| container::Style {
                    background: Some(Background::Color(bar_color)),
                    ..container::Style::default()
                });
            container(
                column![
                    render_seq(num, color, sub_size),
                    bar,
                    render_seq(den, color, sub_size),
                ]
                .spacing(2)
                .align_x(Alignment::Center),
            )
            .padding(Padding {
                top: 0.0,
                right: 3.0,
                bottom: 0.0,
                left: 3.0,
            })
            .into()
        }
        MathNode::Script { base, sup, sub } => {
            let sc_size = (size * 0.72).max(10.0);
            let base_is_tall = contains_tall(std::slice::from_ref(base.as_ref()));
            let base_el = render_node(base, color, size);
            match (sup, sub) {
                (Some(sup_nodes), Some(sub_nodes)) => {
                    let script_gap = if base_is_tall {
                        (size * 0.65).round()
                    } else {
                        1.0
                    };
                    let scripts = column![
                        render_seq(sup_nodes, color, sc_size),
                        render_seq(sub_nodes, color, sc_size),
                    ]
                    .spacing(script_gap)
                    .align_x(Alignment::Start);
                    row![
                        base_el,
                        container(scripts).padding(Padding {
                            top: 0.0,
                            right: 1.0,
                            bottom: 0.0,
                            left: 1.0,
                        })
                    ]
                    .align_y(Alignment::Center)
                    .spacing(0)
                    .into()
                }
                (Some(sup_nodes), None) => {
                    let sup_el = render_seq(sup_nodes, color, sc_size);
                    if base_is_tall {
                        row![
                            base_el,
                            container(sup_el).padding(Padding {
                                top: 0.0,
                                right: 1.0,
                                bottom: 0.0,
                                left: 1.0,
                            })
                        ]
                        .align_y(Alignment::Start)
                        .spacing(0)
                        .into()
                    } else {
                        let lift = (size * 0.56).round();
                        row![
                            base_el,
                            container(sup_el).padding(Padding {
                                top: 0.0,
                                right: 1.0,
                                bottom: lift,
                                left: 1.0,
                            })
                        ]
                        .align_y(Alignment::Center)
                        .spacing(0)
                        .into()
                    }
                }
                (None, Some(sub_nodes)) => {
                    let sub_el = render_seq(sub_nodes, color, sc_size);
                    if base_is_tall {
                        row![
                            base_el,
                            container(sub_el).padding(Padding {
                                top: 0.0,
                                right: 1.0,
                                bottom: 0.0,
                                left: 1.0,
                            })
                        ]
                        .align_y(Alignment::End)
                        .spacing(0)
                        .into()
                    } else {
                        let drop = (size * 0.48).round();
                        row![
                            base_el,
                            container(sub_el).padding(Padding {
                                top: drop,
                                right: 1.0,
                                bottom: 0.0,
                                left: 1.0,
                            })
                        ]
                        .align_y(Alignment::Center)
                        .spacing(0)
                        .into()
                    }
                }
                (None, None) => base_el,
            }
        }
        MathNode::Sqrt { index, body } => {
            let body_w = (estimate_seq_width(body, size) + 6.0).max(14.0);
            let bar_color = Color::from_rgba(color.r, color.g, color.b, 0.85);
            let overbar = container(space::horizontal())
                .width(Length::Fixed(body_w))
                .height(Length::Fixed(1.1))
                .style(move |_| container::Style {
                    background: Some(Background::Color(bar_color)),
                    ..container::Style::default()
                });
            let rad_size = if contains_tall(body) {
                size * 1.45
            } else {
                size * 1.1
            };
            let mut r = row![].align_y(Alignment::Center).spacing(0);
            if let Some(idx_nodes) = index {
                let idx_size = (size * 0.62).max(9.0);
                r = r.push(
                    container(render_seq(idx_nodes, color, idx_size)).padding(Padding {
                        top: 0.0,
                        right: 0.0,
                        bottom: (size * 0.45).round(),
                        left: 0.0,
                    }),
                );
            }
            r = r.push(math_text("√".to_string(), rad_size, font_math_regular(), color));
            r = r.push(
                column![
                    overbar,
                    container(render_seq(body, color, size)).padding(Padding {
                        top: 1.0,
                        right: 3.0,
                        bottom: 0.0,
                        left: 2.0,
                    }),
                ]
                .spacing(1)
                .align_x(Alignment::Center),
            );
            r.into()
        }
        MathNode::BigOp {
            sym,
            stacked_limits,
            sup,
            sub,
        } => {
            let lim_size = (size * 0.68).max(10.0);
            let op_size = if sym == "lim" { size } else { size * 1.4 };
            let op_el = math_text(sym.clone(), op_size, font_math_regular(), color);
            if *stacked_limits {
                let mut col = column![].spacing(0).align_x(Alignment::Center);
                if let Some(sup_nodes) = sup {
                    col = col.push(render_seq(sup_nodes, color, lim_size));
                }
                col = col.push(op_el);
                if let Some(sub_nodes) = sub {
                    col = col.push(render_seq(sub_nodes, color, lim_size));
                }
                container(col)
                    .padding(Padding {
                        top: 0.0,
                        right: 4.0,
                        bottom: 0.0,
                        left: 2.0,
                    })
                    .into()
            } else {
                let mut r = row![op_el].align_y(Alignment::Center).spacing(1);
                if sup.is_some() || sub.is_some() {
                    let mut lim_col = column![].spacing(4).align_x(Alignment::Start);
                    if let Some(sup_nodes) = sup {
                        lim_col = lim_col.push(render_seq(sup_nodes, color, lim_size));
                    }
                    if let Some(sub_nodes) = sub {
                        lim_col = lim_col.push(render_seq(sub_nodes, color, lim_size));
                    }
                    r = r.push(lim_col);
                }
                container(r)
                    .padding(Padding {
                        top: 0.0,
                        right: 4.0,
                        bottom: 0.0,
                        left: 2.0,
                    })
                    .into()
            }
        }
        MathNode::Delim { open, inner, close } => {
            let tall = contains_tall(inner);
            let d_size = if tall { size * 1.45 } else { size };
            let mut r = row![].align_y(Alignment::Center).spacing(1);
            if !open.is_empty() {
                r = r.push(math_text(open.clone(), d_size, font_math_regular(), color));
            }
            r = r.push(render_seq(inner, color, size));
            if !close.is_empty() {
                r = r.push(math_text(close.clone(), d_size, font_math_regular(), color));
            }
            r.into()
        }
        MathNode::Accent {
            mark,
            overbar,
            body,
        } => {
            if *overbar {
                let w = (estimate_seq_width(body, size) + 4.0).max(10.0);
                let bar_color = Color::from_rgba(color.r, color.g, color.b, 0.85);
                let bar = container(space::horizontal())
                    .width(Length::Fixed(w))
                    .height(Length::Fixed(1.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bar_color)),
                        ..container::Style::default()
                    });
                column![bar, render_seq(body, color, size)]
                    .spacing(1)
                    .align_x(Alignment::Center)
                    .into()
            } else {
                column![
                    math_text(mark.clone(), (size * 0.7).max(10.0), font_math_regular(), color),
                    render_seq(body, color, size),
                ]
                .spacing(0)
                .align_x(Alignment::Center)
                .into()
            }
        }
        MathNode::Matrix { open, close, rows } => {
            let cell_size = (size * 0.92).max(12.0);
            let mut grid = column![].spacing(6).align_x(Alignment::Start);
            for r_cells in rows {
                let mut r_row = row![].spacing(14).align_y(Alignment::Center);
                for cell in r_cells {
                    r_row = r_row.push(render_seq(cell, color, cell_size));
                }
                grid = grid.push(r_row);
            }
            let delim_size = (size * (1.2 + 0.35 * rows.len().min(4) as f32)).min(size * 2.6);
            let mut outer = row![].align_y(Alignment::Center).spacing(4);
            if !open.is_empty() {
                outer = outer.push(math_text(
                    open.clone(),
                    delim_size,
                    font_math_regular(),
                    color,
                ));
            }
            outer = outer.push(grid);
            if !close.is_empty() {
                outer = outer.push(math_text(
                    close.clone(),
                    delim_size,
                    font_math_regular(),
                    color,
                ));
            }
            outer.into()
        }
        MathNode::LineBreak => space::horizontal().width(Length::Fixed(0.0)).into(),
    }
}
// ---------------------------------------------------------------------------
// Рекурсивный парсер LaTeX -> Vec<MathNode>
// ---------------------------------------------------------------------------

pub(super) fn parse_seq(chars: &[char], pos: &mut usize, stop_at: Option<char>) -> Vec<MathNode> {
    let mut nodes: Vec<MathNode> = Vec::new();
    while *pos < chars.len() {
        let ch = chars[*pos];
        if Some(ch) == stop_at {
            *pos += 1;
            break;
        }
        if ch.is_whitespace() {
            *pos += 1;
            continue;
        }
        // Конец `\right` или `\end{...}` обрабатывается вызывающей функцией
        if ch == '\\' && (peek_cmd(chars, *pos, "right") || peek_cmd(chars, *pos, "end")) {
            break;
        }
        if ch == '^' || ch == '_' {
            let is_sup = ch == '^';
            *pos += 1;
            let arg = parse_arg(chars, pos);
            attach_script(&mut nodes, is_sup, arg);
            continue;
        }
        if ch == '&' {
            // Маркер выравнивания в aligned/cases — небольшая пауза
            *pos += 1;
            continue;
        }
        if let Some(node) = parse_atom(chars, pos, &nodes) {
            nodes.push(node);
        }
    }
    nodes
}
pub(super) fn attach_script(nodes: &mut Vec<MathNode>, is_sup: bool, arg: Vec<MathNode>) {
    if let Some(last) = nodes.last_mut() {
        match last {
            MathNode::BigOp { sup, sub, .. } => {
                if is_sup {
                    *sup = Some(arg);
                } else {
                    *sub = Some(arg);
                }
                return;
            }
            MathNode::Script { sup, sub, .. } => {
                if is_sup {
                    *sup = Some(arg);
                } else {
                    *sub = Some(arg);
                }
                return;
            }
            _ => {}
        }
    }
    let base = nodes
        .pop()
        .unwrap_or_else(|| MathNode::Text(String::new()));
    let (sup, sub) = if is_sup {
        (Some(arg), None)
    } else {
        (None, Some(arg))
    };
    nodes.push(MathNode::Script {
        base: Box::new(base),
        sup,
        sub,
    });
}
pub(super) fn parse_arg(chars: &[char], pos: &mut usize) -> Vec<MathNode> {
    skip_ws(chars, pos);
    if *pos >= chars.len() {
        return Vec::new();
    }
    if chars[*pos] == '{' {
        *pos += 1;
        return parse_seq(chars, pos, Some('}'));
    }
    if let Some(atom) = parse_atom(chars, pos, &[]) {
        vec![atom]
    } else {
        Vec::new()
    }
}
pub(super) fn parse_raw_group(chars: &[char], pos: &mut usize) -> String {
    skip_ws(chars, pos);
    if *pos >= chars.len() {
        return String::new();
    }
    if chars[*pos] == '{' {
        *pos += 1;
        let mut depth = 1usize;
        let mut out = String::new();
        while *pos < chars.len() && depth > 0 {
            let c = chars[*pos];
            *pos += 1;
            if c == '{' {
                depth += 1;
                out.push(c);
            } else if c == '}' {
                depth -= 1;
                if depth > 0 {
                    out.push(c);
                }
            } else {
                out.push(c);
            }
        }
        return out;
    }
    let c = chars[*pos];
    *pos += 1;
    c.to_string()
}
