#![allow(unused_imports)]
use super::*;
use crate::i18n::{LanguagePref, Locale, t};
use crate::icons::Icon;
use crate::theme::{ThemeMode, font_medium, font_regular};
use crate::{
    ActiveSection, App, CONTENT_MAX_WIDTH, ComposerMode, ConvFilter, FEATURE_MODE_CANVAS,
    FEATURE_MODE_DEEP_RESEARCH, FEATURE_MODE_GUIDED_LEARNING, FEATURE_MODE_IMAGE,
    FEATURE_MODE_MUSIC, FEATURE_MODE_VIDEO, Message, THINKING_HIGH, THINKING_LOW, THINKING_MEDIUM,
    WELCOME_MAX_WIDTH, ghost_btn_style, truncate_single_line,
};
use iced::widget::{button, column, container, mouse_area, row, space, stack, text};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length, Padding, Shadow, Vector};


impl App {
    /// Screenshot capture mode popover shown when clicking `Share screen` or `+ → Attach screenshot`.
    pub(crate) fn view_screenshot_popover_overlay<'a>(
        &'a self,
        is_welcome_view: bool,
    ) -> Element<'a, Message> {
        let pal = &self.palette;
        let loc = self.locale;
        let bg_popover = pal.bg_popover;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_muted = pal.text_muted;

        let item = |icon: Icon,
                    label: &'static str,
                    shortcut: &'static str,
                    msg: Message|
         -> button::Button<'a, Message> {
            let mut r = row![
                icon.view(16.0, text_primary),
                text(label).size(13.5).color(text_primary),
                space::horizontal(),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if !shortcut.is_empty() {
                r = r.push(text(shortcut).size(11.0).color(text_muted));
            }
            button(r)
                .on_press(msg)
                .width(Fill)
                .padding([8, 12])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: if hovered {
                            Some(Background::Color(bg_hover))
                        } else {
                            None
                        },
                        text_color: text_primary,
                        border: Border {
                            radius: 10.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                })
        };

        let list = column![
            item(
                Icon::ScreenShare,
                t(loc, "Area screenshot"),
                "Ctrl+Shift+6",
                Message::StartScreenCaptureMode(crate::capture::ScreenshotMode::Area),
            ),
            item(
                Icon::Laptop,
                t(loc, "Full screen"),
                "",
                Message::StartScreenCaptureMode(crate::capture::ScreenshotMode::FullScreen),
            ),
            item(
                Icon::Canvas,
                t(loc, "Active window"),
                "",
                Message::StartScreenCaptureMode(crate::capture::ScreenshotMode::Window),
            ),
            popover_divider(border_subtle),
            item(
                Icon::Image,
                t(loc, "Paste from clipboard"),
                "Ctrl+V",
                Message::PasteScreenshotFromClipboard,
            ),
        ]
        .spacing(2);

        let card = popover_card(list, 256.0, bg_popover, border_subtle, pal.is_dark);
        let backdrop = mouse_area(container(space::horizontal()).width(Fill).height(Fill))
            .on_press(Message::CloseScreenshotMenu);

        let max_w = if is_welcome_view {
            WELCOME_MAX_WIDTH
        } else {
            CONTENT_MAX_WIDTH
        };
        let aligned_row = container(
            container(
                row![
                    space::horizontal().width(Length::Fixed(40.0)),
                    card,
                    space::horizontal(),
                ]
                .width(Fill),
            )
            .max_width(max_w)
            .width(Fill),
        )
        .padding(Padding {
            top: 0.0,
            right: 24.0,
            bottom: 0.0,
            left: 28.0,
        })
        .center_x(Fill)
        .width(Fill);

        let positioned: Element<'_, Message> = if is_welcome_view {
            column![
                space::vertical().height(Length::FillPortion(54)),
                container(aligned_row)
                    .width(Fill)
                    .height(Length::FillPortion(46)),
            ]
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            column![
                space::vertical().height(Fill),
                aligned_row,
                space::vertical().height(Length::Fixed(94.0)),
            ]
            .width(Fill)
            .height(Fill)
            .into()
        };

        stack![backdrop, positioned].width(Fill).height(Fill).into()
    }
    /// Model picker popover matching the official Gemini app + bottom `Thinking level ▸` submenu.
    pub(crate) fn view_model_popover_overlay(&self, is_welcome_view: bool) -> Element<'_, Message> {
        let pal = &self.palette;
        let loc = self.locale;
        let bg_popover = pal.bg_popover;
        let bg_hover = pal.bg_hover;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let accent = pal.accent;

        let active_model = self.selected_model();
        let active_id = active_model.map(|m| m.id.as_str());
        let supports_thinking = active_model.is_some_and(|m| m.supports_thinking);

        let mut list = column![].spacing(2);
        let models = self.picker_models();
        if models.is_empty() {
            let empty_el: Element<'_, Message> = if self.models_loading {
                crate::loading::inline(
                    pal,
                    self.loading_phase,
                    t(loc, "Loading available models..."),
                    13.0,
                    text_secondary,
                )
            } else {
                text(t(loc, "No available models."))
                    .size(13)
                    .color(text_secondary)
                    .into()
            };
            list = list.push(container(empty_el).padding([10, 12]));
        } else {
            for m in models {
                let is_selected = active_id == Some(m.id.as_str());
                let subtitle = m.picker_subtitle();

                let mut label_col = column![
                    text(m.picker_heading())
                        .size(13.5)
                        .font(font_medium())
                        .color(if is_selected { text_strong } else { text_primary }),
                ]
                .spacing(2);

                if !subtitle.is_empty() {
                    label_col = label_col.push(
                        text(subtitle)
                            .size(12)
                            .color(text_secondary)
                            .wrapping(text::Wrapping::WordOrGlyph),
                    );
                }

                let mut item_row = row![label_col, space::horizontal()]
                    .spacing(12)
                    .align_y(Alignment::Center);
                if is_selected {
                    item_row = item_row.push(Icon::Check.view(16.0, accent));
                }

                let id_clone = m.id.clone();
                let item_btn = button(item_row)
                    .on_press(Message::SelectModel(id_clone))
                    .width(Fill)
                    .padding([8, 12])
                    .style(move |_, status| {
                        let hovered = matches!(status, button::Status::Hovered);
                        let bg = if is_selected {
                            Some(Background::Color(accent_soft))
                        } else if hovered {
                            Some(Background::Color(bg_hover))
                        } else {
                            None
                        };
                        button::Style {
                            background: bg,
                            text_color: text_primary,
                            border: Border {
                                radius: 12.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }
                    });
                list = list.push(item_btn);
            }
        }

        // Thinking Level section — shown at the bottom only for models that support it
        if supports_thinking {
            list = list.push(popover_divider(border_subtle));
            let cur_level_label = match self.thinking_level {
                THINKING_LOW => t(loc, "Low"),
                THINKING_HIGH => t(loc, "High"),
                _ => t(loc, "Medium"),
            };
            let sub_open = self.thinking_submenu_open;
            let thinking_row = button(
                row![
                    text(t(loc, "Thinking level"))
                        .size(13.5)
                        .font(font_medium())
                        .color(text_primary),
                    space::horizontal(),
                    text(cur_level_label).size(12).color(text_secondary),
                    if sub_open {
                        Icon::ChevronUp.view(14.0, text_secondary)
                    } else {
                        Icon::ChevronRight.view(14.0, text_secondary)
                    },
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(Message::ToggleThinkingSubmenu)
            .width(Fill)
            .padding([8, 12])
            .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 10.0));
            list = list.push(thinking_row);

            if sub_open {
                let levels = [
                    (THINKING_LOW, t(loc, "Low"), t(loc, "Fast & efficient")),
                    (THINKING_MEDIUM, t(loc, "Medium"), t(loc, "Balanced depth")),
                    (THINKING_HIGH, t(loc, "High"), t(loc, "Extra thorough")),
                ];
                let mut sub_col = column![].spacing(2).padding(Padding {
                    top: 2.0,
                    right: 0.0,
                    bottom: 2.0,
                    left: 8.0,
                });
                for (code, title, desc) in levels {
                    let selected = self.thinking_level == code
                        || (self.thinking_level == 0 && code == THINKING_MEDIUM);
                    let mut r = row![
                        column![
                            text(title)
                                .size(13)
                                .font(font_medium())
                                .color(if selected { text_strong } else { text_primary }),
                            text(desc).size(11.5).color(text_secondary),
                        ]
                        .spacing(1)
                        .width(Fill),
                    ]
                    .spacing(8)
                    .width(Fill)
                    .align_y(Alignment::Center);
                    if selected {
                        r = r.push(Icon::Check.view(15.0, accent));
                    }
                    sub_col = sub_col.push(
                        button(r)
                            .on_press(Message::SelectThinkingLevel(code))
                            .width(Fill)
                            .padding([7, 10])
                            .style(move |_, status| {
                                let hovered = matches!(status, button::Status::Hovered);
                                button::Style {
                                    background: if selected {
                                        Some(Background::Color(accent_soft))
                                    } else if hovered {
                                        Some(Background::Color(bg_hover))
                                    } else {
                                        None
                                    },
                                    text_color: text_primary,
                                    border: Border {
                                        radius: 10.0.into(),
                                        ..Border::default()
                                    },
                                    ..button::Style::default()
                                }
                            }),
                    );
                }
                list = list.push(sub_col);
            }
        }

        let card = popover_card(list, 310.0, bg_popover, border_subtle, pal.is_dark);
        let backdrop = mouse_area(container(space::horizontal()).width(Fill).height(Fill))
            .on_press(Message::CloseModelMenu);

        let max_w = if is_welcome_view {
            WELCOME_MAX_WIDTH
        } else {
            CONTENT_MAX_WIDTH
        };
        let aligned_row = container(
            container(row![space::horizontal(), card].width(Fill))
                .max_width(max_w)
                .width(Fill),
        )
        .padding(Padding {
            top: 0.0,
            right: 44.0,
            bottom: 0.0,
            left: 24.0,
        })
        .center_x(Fill)
        .width(Fill);

        let positioned: Element<'_, Message> = if is_welcome_view {
            column![
                space::vertical().height(Length::FillPortion(54)),
                container(aligned_row)
                    .width(Fill)
                    .height(Length::FillPortion(46)),
            ]
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            column![
                space::vertical().height(Fill),
                aligned_row,
                space::vertical().height(Length::Fixed(94.0)),
            ]
            .width(Fill)
            .height(Fill)
            .into()
        };

        stack![backdrop, positioned].width(Fill).height(Fill).into()
    }
}
