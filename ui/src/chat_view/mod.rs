#![allow(unused_imports)]
use crate::glow::WelcomeGlow;
use crate::i18n::t;
use crate::icons::{Icon, sparkle_color};
use crate::markdown_view;
use crate::theme::{AppTheme, font_medium, font_regular, font_semibold, mix};
use crate::{
    ActiveSection, App, CHAT_SCROLL_ID, CONTENT_MAX_WIDTH, ChatMessage, ChatViewport, ComposerMode,
    Message,
    Role, THINKING_HIGH, THINKING_LOW, WELCOME_MAX_WIDTH, chunk_elements, feature_mode_label,
    format_turn_timestamp, ghost_btn_style, is_attachment_image, local_day_number,
    truncate_single_line,
};
use iced::widget::{
    button, canvas, column, container, image, row, scrollable, space, stack, text, text_editor,
    tooltip,
};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Fill, Length, Padding, Shadow,
    Vector, keyboard,
};
use std::borrow::Cow;

const MAX_ERROR_BANNER_CHARS: usize = 240;

mod composer;
mod composer_attachments;
mod composer_right;
mod helpers;
mod main_top_bar;
mod main_view;
mod message;
mod message_body;
mod message_footer;
mod message_tool_card_output;
mod message_tool_card_top;
mod message_tools_collapsed;
mod message_tools_expanded;
mod message_user;
mod welcome;
#[cfg(test)]
mod tests;

pub(crate) use helpers::format_error_banner_text;
use helpers::*;

impl App {
    fn view_chat_composer_dock(&self) -> Element<'_, Message> {
        let pal = &self.palette;
        let mut dock_col = column![]
            .spacing(7)
            .align_x(Alignment::Center)
            .max_width(CONTENT_MAX_WIDTH)
            .width(Fill);
        if let Some(queued_panel) = self.view_queued_panel() {
            dock_col = dock_col.push(queued_panel);
        }
        dock_col = dock_col.push(self.view_composer(false)).push(
            text(t(
                self.locale,
                "Gemini can make mistakes, so double-check it.",
            ))
            .size(11)
            .color(pal.text_muted),
        );
        container(dock_col)
        .padding(Padding {
            top: 8.0,
            right: 24.0,
            bottom: 12.0,
            left: 24.0,
        })
        .center_x(Fill)
        .width(Fill)
        .into()
    }

    /// Rounded card composer matching the original: "Ask Gemini", left `+` & Share screen, right model selector & mic/send.
    pub(crate) fn wrap_section_page<'a>(
        &'a self,
        content: iced::widget::Column<'a, Message>,
    ) -> Element<'a, Message> {
        let scroll_fg = self.palette.text_primary;
        scrollable(
            container(
                content
                    .padding(Padding {
                        top: 8.0,
                        right: 28.0,
                        bottom: 28.0,
                        left: 28.0,
                    })
                    .max_width(CONTENT_MAX_WIDTH)
                    .width(Fill),
            )
            .center_x(Fill)
            .width(Fill),
        )
        .height(Fill)
        .width(Fill)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::default().width(5).scroller_width(5),
        ))
        .style(move |_, status| AppTheme::subtle_scrollable_style_with_fg(scroll_fg, status))
        .into()
    }

}
