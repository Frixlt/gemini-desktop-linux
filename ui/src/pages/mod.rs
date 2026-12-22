#![allow(unused_imports)]
use crate::i18n::{Locale, t};
use crate::icons::Icon;
use crate::theme::{font_medium, font_regular, font_semibold, mix};
use crate::{
    ActiveSection, App, CONTENT_MAX_WIDTH, FEATURE_MODE_FLASHCARDS, FEATURE_MODE_GUIDED_LEARNING,
    FEATURE_MODE_QUIZ, Message, WELCOME_MAX_WIDTH, card_style, ghost_btn_style,
    truncate_single_line,
};
use iced::widget::{button, column, container, image, row, space, stack, text, text_editor, text_input};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Fill, Length, Padding, Shadow, Vector,
};


mod gems;
mod images;
mod library;
mod notebooks;
mod notebooks_editor;
mod personalize;
mod schedules;
mod schedules_recommended;
mod student;
mod usage_limits;
mod videos;

pub(crate) use usage_limits::format_usage_reset_secs;

fn thin_divider<'a>(color: Color) -> Element<'a, Message> {
    container(space::horizontal())
        .width(Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            ..container::Style::default()
        })
        .into()
}

fn group_card_style(bg: Color, border_col: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            radius: 18.0.into(),
            width: 1.0,
            color: border_col,
        },
        ..container::Style::default()
    }
}
