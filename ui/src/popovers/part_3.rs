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
    /// Connector/skill/MCP mention popover shown when typing `@` in the composer.
    pub(crate) fn view_mention_popover_overlay(&self, is_welcome_view: bool) -> Element<'_, Message> {
        let Some(query) = &self.mention_query else {
            return container(space::horizontal()).into();
        };
        let pal = &self.palette;
        let loc = self.locale;
        let bg_popover = pal.bg_popover;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let accent = pal.accent;

        let q_lower = query.to_ascii_lowercase();
        let mut candidates: Vec<(String, String, String)> = vec![
            crate::computer_use::mention_entry(loc),
            (
                "Google Drive".into(),
                t(loc, "Search & summarize Drive files").into(),
                t(loc, "Connector").into(),
            ),
            (
                "Gmail".into(),
                t(loc, "Search emails & draft replies").into(),
                t(loc, "Connector").into(),
            ),
            (
                "Google Calendar".into(),
                t(loc, "View & create calendar events").into(),
                t(loc, "Connector").into(),
            ),
            (
                "YouTube".into(),
                t(loc, "Search videos & summarize content").into(),
                t(loc, "Connector").into(),
            ),
            (
                "user-instructions".into(),
                t(loc, "Apply my custom instructions").into(),
                t(loc, "Skill").into(),
            ),
        ];
        for srv in &self.remote_status.mcp_servers {
            let name = if !srv.display_name.is_empty() {
                srv.display_name.clone()
            } else {
                srv.server_id.clone()
            };
            if !name.is_empty() {
                candidates.push((name, t(loc, "Local MCP server").into(), "MCP".into()));
            }
        }
        let filtered: Vec<(String, String, String)> = candidates
            .into_iter()
            .filter(|(n, d, _)| {
                q_lower.is_empty()
                    || n.to_ascii_lowercase().contains(&q_lower)
                    || d.to_ascii_lowercase().contains(&q_lower)
            })
            .take(7)
            .collect();

        let mut list = column![
            container(
                text(t(loc, "@ Mentions — Connectors & MCP"))
                    .size(11.5)
                    .font(font_medium())
                    .color(text_secondary),
            )
            .padding([5, 10]),
        ]
        .spacing(2);

        if filtered.is_empty() {
            list = list.push(
                container(
                    text(t(loc, "No matching connectors or MCP servers"))
                        .size(12.5)
                        .color(text_secondary),
                )
                .padding([8, 10]),
            );
        } else {
            for (name, desc, badge) in filtered {
                let insert_val = name.clone();
                let r = row![
                    Icon::Sparkle.view(14.0, accent),
                    column![
                        text(format!("@{name}"))
                            .size(13)
                            .font(font_medium())
                            .color(text_primary),
                        text(desc).size(11.5).color(text_secondary),
                    ]
                    .spacing(1)
                    .width(Fill),
                    text(badge)
                        .size(11)
                        .color(text_secondary)
                        .wrapping(text::Wrapping::None),
                ]
                .spacing(8)
                .width(Fill)
                .align_y(Alignment::Center);
                list = list.push(
                    button(r)
                        .on_press(Message::InsertMention(insert_val))
                        .width(Fill)
                        .padding([7, 10])
                        .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 10.0)),
                );
            }
        }

        let card = popover_card(list, 360.0, bg_popover, border_subtle, pal.is_dark);
        let backdrop = mouse_area(container(space::horizontal()).width(Fill).height(Fill))
            .on_press(Message::CloseMentionMenu);

        let max_w = if is_welcome_view {
            WELCOME_MAX_WIDTH
        } else {
            CONTENT_MAX_WIDTH
        };
        let aligned_row = container(
            container(row![card, space::horizontal()].width(Fill))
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
                space::vertical().height(Length::Fixed(self.composer_popover_bottom_offset(104.0))),
            ]
            .width(Fill)
            .height(Fill)
            .into()
        };

        stack![backdrop, positioned].width(Fill).height(Fill).into()
    }
    /// Floating popover shown to the right of sidebar `More` (`Personalize`, `Videos` — 1:1 with official app; Gems moved to Settings).
    pub(crate) fn view_more_popover_overlay(&self) -> Element<'_, Message> {
        let pal = &self.palette;
        let loc = self.locale;
        let bg_popover = pal.bg_popover;
        let bg_hover = pal.bg_hover;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let accent = pal.accent;

        let item = |icon: Icon, label: &'static str, active: bool, sec: ActiveSection| {
            button(
                row![
                    icon.view(16.0, if active { accent } else { text_primary }),
                    text(label)
                        .size(13.5)
                        .font(if active { font_medium() } else { font_regular() })
                        .color(if active { text_strong } else { text_primary }),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .on_press(Message::SwitchSection(sec))
            .width(Fill)
            .padding([8, 12])
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: if active {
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
            })
        };

        let list = column![
            item(
                Icon::Tune,
                t(loc, "Personalize"),
                self.active_section == ActiveSection::Personalize,
                ActiveSection::Personalize,
            ),
            item(
                Icon::Video,
                t(loc, "Videos"),
                self.active_section == ActiveSection::Videos,
                ActiveSection::Videos,
            ),
        ]
        .spacing(2);

        let card = popover_card(list, 200.0, bg_popover, border_subtle, pal.is_dark);
        let backdrop = mouse_area(container(space::horizontal()).width(Fill).height(Fill))
            .on_press(Message::CloseMoreMenu);

        let top = more_popover_top(self.sidebar_scroll_y, self.window_height);
        let positioned = container(card)
            .padding(Padding {
                top,
                right: 0.0,
                bottom: 0.0,
                left: (self.sidebar_width - 36.0).max(16.0),
            })
            .width(Fill)
            .height(Fill);

        stack![backdrop, positioned].width(Fill).height(Fill).into()
    }
}
