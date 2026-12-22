#![allow(unused_imports)]
use super::*;

use std::collections::HashMap;

use iced::widget::{button, column, container, rich_text, row, scrollable, space, span, text};
use iced::{Alignment, Background, Border, Color, Element, Fill, Font, Length};

use crate::i18n::{Locale, t};
use crate::ipc_inspector::FileDiffEntry;
use crate::theme::{AppTheme, font_medium};
use crate::{Message, ghost_btn_style};


pub(super) fn render_plain_line<'a>(
    old_no: Option<usize>,
    new_no: Option<usize>,
    marker: char,
    content: &'a str,
    num_color: Color,
    fg: Color,
    bg: Option<Color>,
) -> Element<'a, Message> {
    let line_row = row![
        line_num_cell(old_no, num_color),
        line_num_cell(new_no, num_color),
        text(marker.to_string())
            .font(Font::MONOSPACE)
            .size(12.0)
            .color(fg)
            .width(Length::Fixed(14.0)),
        text(content.to_string())
            .font(Font::MONOSPACE)
            .size(12.0)
            .color(fg)
            .wrapping(text::Wrapping::None)
            .width(Length::Shrink),
    ]
    .spacing(6)
    .align_y(Alignment::Start)
    .width(Length::Shrink);

    container(line_row)
        .padding([1, 8])
        .width(Length::Shrink)
        .style(move |_| container::Style {
            background: bg.map(Background::Color),
            ..container::Style::default()
        })
        .into()
}
pub(super) fn render_gap_bar<'a>(
    path: &str,
    gap_idx: usize,
    remaining: usize,
    pal: &AppTheme,
    loc: Locale,
) -> Element<'a, Message> {
    let bg_chip = pal.bg_chip;
    let bg_hover = pal.bg_hover;
    let border_subtle = pal.border_subtle;
    let text_primary = pal.text_primary;
    let text_secondary = pal.text_secondary;
    let text_muted = pal.text_muted;
    container(
        row![
            text(format!("+{remaining} {}", t(loc, "more lines")))
                .size(11.5)
                .color(text_muted),
            space::horizontal(),
            button(
                text("+10")
                    .size(11.0)
                    .font(font_medium())
                    .color(text_secondary),
            )
            .on_press(Message::ExpandDiffGap(path.to_string(), gap_idx, 10))
            .padding([2, 8])
            .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 6.0)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding([4, 10])
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(bg_chip)),
        border: Border {
            width: 1.0,
            color: border_subtle,
            ..Border::default()
        },
        ..container::Style::default()
    })
    .into()
}
