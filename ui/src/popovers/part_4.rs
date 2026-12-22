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
    /// Floating filter menu shown when clicking sidebar conversation filter (`Y`) (`All`, `Ready`, `Needs review`, `In progress`, `Pinned`).
    pub(crate) fn view_filter_popover_overlay<'a>(&'a self) -> Element<'a, Message> {
        let pal = &self.palette;
        let loc = self.locale;
        let bg_popover = pal.bg_popover;
        let bg_hover = pal.bg_hover;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_muted = pal.text_muted;
        let accent = pal.accent;

        let agent_count = self
            .conversations
            .iter()
            .filter(|c| c.is_subagent_conversation())
            .count();
        let regular_count = self.conversations.len().saturating_sub(agent_count);

        let type_options: Vec<(ConvFilter, Option<Icon>, Option<usize>)> =
            if self.subagent_folder_mode {
                vec![(ConvFilter::All, None, Some(self.conversations.len()))]
            } else {
                vec![
                    (ConvFilter::All, None, Some(self.conversations.len())),
                    (ConvFilter::ChatsOnly, Some(Icon::NewChat), Some(regular_count)),
                    (ConvFilter::AgentsOnly, Some(Icon::Sparkle), Some(agent_count)),
                ]
            };
        let status_options: [(ConvFilter, Option<Icon>, Option<usize>); 4] = [
            (ConvFilter::Ready, Some(Icon::Unread), None),
            (ConvFilter::NeedsAttention, Some(Icon::Flag), None),
            (ConvFilter::InProgress, Some(Icon::Progress), None),
            (ConvFilter::PinnedOnly, Some(Icon::Pin), None),
        ];

        let mut list = column![].spacing(2);
        let push_item = |list: iced::widget::Column<'a, Message>,
                         filter: ConvFilter,
                         icon_opt: Option<Icon>,
                         count_opt: Option<usize>|
         -> iced::widget::Column<'a, Message> {
            let selected = self.conv_filter == filter;
            let mut r = row![].spacing(9).align_y(Alignment::Center);
            if filter == ConvFilter::Ready {
                // Match the official app by marking 'Ready' with a blue dot.
                let dot = container(space::horizontal())
                    .width(Length::Fixed(8.0))
                    .height(Length::Fixed(8.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(accent)),
                        border: Border {
                            radius: 4.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    });
                r = r.push(
                    container(dot)
                        .width(Length::Fixed(15.0))
                        .center_x(Length::Fixed(15.0)),
                );
            } else if let Some(ic) = icon_opt {
                let ic_col = match filter {
                    ConvFilter::NeedsAttention => pal.warning,
                    ConvFilter::AgentsOnly => accent,
                    _ => text_primary,
                };
                r = r.push(ic.view(15.0, ic_col));
            } else {
                r = r.push(Icon::Filter.view(14.5, text_primary));
            }
            r = r
                .push(
                    text(t(loc, filter.label()))
                        .size(13.5)
                        .font(if selected { font_medium() } else { font_regular() })
                        .color(if selected { text_strong } else { text_primary }),
                )
                .push(space::horizontal());
            if let Some(cnt) = count_opt {
                r = r.push(text(cnt.to_string()).size(11.5).color(text_muted));
            }
            if selected {
                r = r.push(Icon::Check.view(15.0, accent));
            }

            list.push(
                button(r)
                    .on_press(Message::SetConvFilter(filter))
                    .width(Fill)
                    .padding([8, 11])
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
            )
        };

        for (filter, icon_opt, count_opt) in type_options {
            list = push_item(list, filter, icon_opt, count_opt);
        }
        list = list.push(popover_divider(border_subtle));
        for (filter, icon_opt, count_opt) in status_options {
            list = push_item(list, filter, icon_opt, count_opt);
        }

        let card = popover_card(list, 224.0, bg_popover, border_subtle, pal.is_dark);
        let backdrop = mouse_area(container(space::horizontal()).width(Fill).height(Fill))
            .on_press(Message::CloseFilterMenu);

        let top = filter_popover_top(
            self.notebooks.len(),
            self.sidebar_scroll_y,
            self.window_height,
        );
        let positioned = container(card)
            .padding(Padding {
                top,
                right: 0.0,
                bottom: 0.0,
                left: (self.sidebar_width - 88.0).max(16.0),
            })
            .width(Fill)
            .height(Fill);

        stack![backdrop, positioned].width(Fill).height(Fill).into()
    }
    /// Context menu shown when clicking `⋮` on a sidebar conversation (Share, Pin, Rename, Unread, Add to notebook, Delete).
    pub(crate) fn view_conv_menu_popover_overlay(&self) -> Element<'_, Message> {
        let Some(target_id) = &self.conv_menu_target else {
            return container(space::horizontal()).into();
        };
        let Some(conv) = self
            .conversations
            .iter()
            .find(|c| &c.conversation_id == target_id)
        else {
            return container(space::horizontal()).into();
        };

        let pal = &self.palette;
        let loc = self.locale;
        let bg_popover = pal.bg_popover;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let is_dark = pal.is_dark;

        let cid = conv.conversation_id.clone();
        let title = conv.title.clone();
        let pinned = conv.pinned;
        let has_unread = conv.has_unread;

        let row_btn = |icon: Icon, label: String, color: Color, msg: Message| {
            button(
                row![
                    icon.view(15.5, color),
                    text(label).size(13.5).color(color),
                    space::horizontal(),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .on_press(msg)
            .width(Fill)
            .padding([8, 12])
            .style(move |_, status| ghost_btn_style(status, bg_hover, color, 10.0))
        };

        let mut nb_row = row![
            Icon::Notebook.view(15.5, text_primary),
            text(t(loc, "Add to notebook")).size(13.5).color(text_primary),
            space::horizontal(),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if self.conv_menu_notebook_sub {
            nb_row = nb_row.push(Icon::ChevronUp.view(14.0, text_secondary));
        }

        // Match the official app: 6 items in a uniform tone with no header, dividers, or danger-color highlight.
        let mut list = column![
            row_btn(
                Icon::NewChat,
                t(loc, "Open in new window").into(),
                text_primary,
                Message::OpenConversationInNewWindow(cid.clone()),
            ),
            row_btn(
                Icon::Share,
                t(loc, "Share chat").into(),
                text_primary,
                Message::ShareConversation(cid.clone(), title.clone()),
            ),
            row_btn(
                if pinned { Icon::PinFilled } else { Icon::Pin },
                t(loc, if pinned { "Unpin" } else { "Pin" }).into(),
                text_primary,
                Message::TogglePinConversation(cid.clone(), !pinned),
            ),
            row_btn(
                if self.chat_notify.is_enabled(&cid) {
                    Icon::BellRing
                } else {
                    Icon::Bell
                },
                t(
                    loc,
                    if self.chat_notify.is_enabled(&cid) {
                        "Disable notifications"
                    } else {
                        "Notify on finish / approval"
                    },
                )
                .into(),
                text_primary,
                Message::ToggleChatNotify(cid.clone()),
            ),
            row_btn(
                Icon::Edit,
                t(loc, "Rename").into(),
                text_primary,
                Message::StartRename(cid.clone(), title),
            ),
            row_btn(
                Icon::Unread,
                t(
                    loc,
                    if has_unread {
                        "Mark as read"
                    } else {
                        "Mark as unread"
                    },
                )
                .into(),
                text_primary,
                Message::ToggleUnreadConversation(cid.clone(), !has_unread),
            ),
            button(nb_row)
                .on_press(Message::ToggleConvMenuNotebookSub)
                .width(Fill)
                .padding([8, 12])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 10.0)),
        ]
        .spacing(2);

        if self.conv_menu_notebook_sub {
            let mut nb_sub = column![].spacing(1).padding(Padding {
                top: 2.0,
                right: 0.0,
                bottom: 2.0,
                left: 14.0,
            });
            for nb in self.notebooks.iter().take(6) {
                nb_sub = nb_sub.push(
                    button(
                        row![
                            Icon::Notebook.view(13.0, text_secondary),
                            text(truncate_single_line(t(loc, &nb.title), 20))
                                .size(12.5)
                                .color(text_primary),
                        ]
                        .spacing(7)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::AddConvToNotebook(cid.clone(), nb.id.clone()))
                    .width(Fill)
                    .padding([6, 10])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
                );
            }
            if self.notebooks.is_empty() {
                nb_sub = nb_sub.push(
                    container(text(t(loc, "No notebooks")).size(12).color(text_secondary))
                        .padding([5, 10]),
                );
            }
            list = list.push(nb_sub);
        }

        list = list.push(row_btn(
            Icon::Trash,
            t(loc, "Delete").into(),
            text_primary,
            Message::DeleteConversation(cid),
        ));

        let card_width = if self.conv_menu_notebook_sub {
            216.0
        } else {
            194.0
        };
        let shadow_alpha = if is_dark { 0.44 } else { 0.12 };
        let card = container(list)
            .width(Length::Fixed(card_width))
            .padding(6)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_popover)),
                border: Border {
                    radius: 14.0.into(),
                    width: if is_dark { 1.0 } else { 0.0 },
                    color: border_subtle,
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, shadow_alpha),
                    offset: Vector::new(0.0, 6.0),
                    blur_radius: 22.0,
                },
                ..container::Style::default()
            });

        let backdrop = mouse_area(container(space::horizontal()).width(Fill).height(Fill))
            .on_press(Message::CloseConvMenu);

        // Compute the clicked conversation row's vertical position relative to the sidebar scroll offset and window height.
        let filtered = self.filtered_conversations();
        let row_idx = filtered
            .iter()
            .position(|c| c.conversation_id == *target_id)
            .unwrap_or(0);
        let nb_visible = self.notebooks.len().min(3) as f32;
        let conv_list_start_y = 50.0 + 214.0 + (100.0 + nb_visible * 33.0) + 42.0 + 6.0;
        let row_y = conv_list_start_y + (row_idx as f32) * 34.0 - self.sidebar_scroll_y;
        let est_menu_h = if self.conv_menu_notebook_sub {
            232.0 + (self.notebooks.len().clamp(1, 6) as f32) * 30.0
        } else {
            232.0
        };
        let max_top = (self.window_height - est_menu_h - 20.0).max(56.0);
        let top = (row_y + 16.0).clamp(56.0, max_top);

        let positioned = container(card)
            .padding(Padding {
                top,
                right: 0.0,
                bottom: 0.0,
                left: (self.sidebar_width - 10.0).max(16.0),
            })
            .width(Fill)
            .height(Fill);

        stack![backdrop, positioned].width(Fill).height(Fill).into()
    }
}
