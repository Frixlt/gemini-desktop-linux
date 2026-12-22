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
    /// Drop-up settings menu popover matching the official app when clicking `⚙` at the bottom of the sidebar.
    pub(crate) fn view_settings_popover_overlay<'a>(&'a self) -> Element<'a, Message> {
        let pal = &self.palette;
        let loc = self.locale;
        let bg_popover = pal.bg_popover;
        let bg_hover = pal.bg_hover;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;

        let section_hdr = |label: &'static str| {
            container(
                text(label)
                    .size(11.5)
                    .font(font_medium())
                    .color(text_muted),
            )
            .padding(Padding {
                top: 8.0,
                right: 12.0,
                bottom: 4.0,
                left: 12.0,
            })
        };

        let menu_row = |icon: Icon,
                        label: &'static str,
                        trailing: Option<Element<'a, Message>>,
                        msg: Message|
         -> button::Button<'a, Message> {
            let mut r = row![
                icon.view(16.0, text_primary),
                text(label).size(13.5).color(text_primary),
                space::horizontal(),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if let Some(tr) = trailing {
                r = r.push(tr);
            }
            button(r)
                .on_press(msg)
                .width(Fill)
                .padding([8, 12])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 10.0))
        };

        let theme_chev = if self.settings_theme_sub {
            Icon::ChevronUp.view(14.0, text_secondary)
        } else {
            Icon::ChevronRight.view(14.0, text_secondary)
        };
        let lang_chev = if self.settings_lang_sub {
            Icon::ChevronUp.view(14.0, text_secondary)
        } else {
            Icon::ChevronRight.view(14.0, text_secondary)
        };

        let mut list = column![section_hdr(t(loc, "Account"))].spacing(2);

        if !self.accounts.is_empty() {
            for acc in &self.accounts {
                let label = if !acc.email.is_empty() {
                    acc.email.as_str()
                } else if !acc.name.is_empty() {
                    acc.name.as_str()
                } else {
                    acc.profile.as_str()
                };
                let is_active = acc.active;
                let prof_for_switch = acc.profile.clone();
                let prof_for_win = acc.profile.clone();
                let switch_btn = button(
                    row![
                        if is_active {
                            Icon::Check.view(13.5, accent)
                        } else {
                            Icon::Sparkle.view(13.0, text_secondary)
                        },
                        text(truncate_single_line(label, 24))
                            .size(12.5)
                            .font(if is_active { font_medium() } else { font_regular() })
                            .color(if is_active { accent } else { text_primary }),
                        space::horizontal(),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .on_press_maybe(if is_active || self.account_action_busy {
                    None
                } else {
                    Some(Message::SwitchAccount(prof_for_switch))
                })
                .width(Fill)
                .padding([6, 10])
                .style(move |_, status| {
                    if is_active {
                        button::Style {
                            background: Some(Background::Color(accent_soft)),
                            text_color: accent,
                            border: Border {
                                radius: 10.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }
                    } else {
                        ghost_btn_style(status, bg_hover, text_primary, 10.0)
                    }
                });

                let win_btn = button(
                    container(Icon::Share.view(13.0, text_secondary)).center(Fill),
                )
                .on_press_maybe(if self.account_action_busy {
                    None
                } else {
                    Some(Message::OpenAccountWindow(prof_for_win))
                })
                .padding(0)
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(28.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0));

                list = list.push(
                    row![switch_btn, win_btn]
                        .spacing(4)
                        .align_y(Alignment::Center),
                );
            }
            list = list.push(popover_divider(border_subtle));
        }

        list = list
            .push(menu_row(
                Icon::Clock,
                t(loc, "Usage limits"),
                None,
                Message::SwitchSection(ActiveSection::UsageLimits),
            ))
            .push(popover_divider(border_subtle))
            .push(section_hdr(t(loc, "Preferences")))
            .push(menu_row(
                Icon::Sparkle,
                t(loc, "Personal Intelligence"),
                None,
                Message::SwitchSection(ActiveSection::Personalize),
            ))
            .push(menu_row(
                Icon::Gem,
                "Gems",
                None,
                Message::OpenGemsFromSettings,
            ))
            .push(menu_row(
                Icon::Tune,
                t(loc, "Theme"),
                Some(
                    row![
                        text(self.theme_mode.label_for(loc))
                            .size(11.5)
                            .color(text_secondary),
                        theme_chev,
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .into(),
                ),
                Message::ToggleSettingsThemeSub,
            ))
            .spacing(1);

        if self.settings_theme_sub {
            let mut sub = row![].spacing(4).padding(Padding {
                top: 2.0,
                right: 10.0,
                bottom: 4.0,
                left: 34.0,
            });
            for mode in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
                let active = self.theme_mode == mode;
                sub = sub.push(
                    button(
                        text(mode.label_for(loc))
                            .size(12)
                            .font(if active { font_medium() } else { font_regular() })
                            .color(if active { accent } else { text_primary }),
                    )
                    .on_press(Message::SetThemeMode(mode))
                    .padding([5, 10])
                    .style(move |_, status| {
                        let h = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if active {
                                accent_soft
                            } else if h {
                                bg_hover
                            } else {
                                Color::TRANSPARENT
                            })),
                            text_color: if active { accent } else { text_primary },
                            border: Border {
                                radius: 10.0.into(),
                                width: if active { 1.0 } else { 0.0 },
                                color: accent,
                            },
                            ..button::Style::default()
                        }
                    }),
                );
            }
            list = list.push(sub);
        }

        list = list.push(menu_row(
            Icon::Book,
            t(loc, "Language"),
            Some(
                row![
                    text(self.language_pref.label(loc))
                        .size(11.5)
                        .color(text_secondary),
                    lang_chev,
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .into(),
            ),
            Message::ToggleSettingsLangSub,
        ));

        if self.settings_lang_sub {
            let lang_pill = |pref: LanguagePref| {
                let active = self.language_pref == pref;
                button(
                    text(pref.label(loc))
                        .size(12)
                        .font(if active { font_medium() } else { font_regular() })
                        .color(if active { accent } else { text_primary }),
                )
                .on_press(Message::SetLanguagePref(pref))
                .padding([5, 9])
                .style(move |_, status| {
                    let h = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if active {
                            accent_soft
                        } else if h {
                            bg_hover
                        } else {
                            Color::TRANSPARENT
                        })),
                        text_color: if active { accent } else { text_primary },
                        border: Border {
                            radius: 10.0.into(),
                            width: if active { 1.0 } else { 0.0 },
                            color: accent,
                        },
                        ..button::Style::default()
                    }
                })
            };
            let sub = column![
                row![
                    lang_pill(LanguagePref::System),
                    lang_pill(LanguagePref::Ru),
                    lang_pill(LanguagePref::En),
                ]
                .spacing(4),
                row![
                    lang_pill(LanguagePref::Ko),
                    lang_pill(LanguagePref::Ja),
                    lang_pill(LanguagePref::Zh),
                ]
                .spacing(4),
            ]
            .spacing(4)
            .padding(Padding {
                top: 2.0,
                right: 10.0,
                bottom: 4.0,
                left: 34.0,
            });
            list = list.push(sub);
        }

        list = list
            .push(menu_row(
                Icon::Laptop,
                t(loc, "Tasks & Remote"),
                None,
                Message::OpenSettingsModal,
            ))
            .push(popover_divider(border_subtle))
            .push(menu_row(
                Icon::Settings,
                t(loc, "All settings & devices"),
                None,
                Message::OpenSettingsModal,
            ))
            .push(menu_row(
                Icon::Refresh,
                t(loc, "Sync now"),
                None,
                Message::RefreshAll,
            ));

        let _ = text_strong;
        let card = popover_card(list, 254.0, bg_popover, border_subtle, pal.is_dark);
        let backdrop = mouse_area(container(space::horizontal()).width(Fill).height(Fill))
            .on_press(Message::CloseSettingsMenu);

        let positioned = container(
            column![space::vertical().height(Fill), card]
                .width(Fill)
                .height(Fill),
        )
        .padding(Padding {
            top: 24.0,
            right: 0.0,
            bottom: 14.0,
            left: (self.sidebar_width - 28.0).max(16.0),
        })
        .width(Fill)
        .height(Fill);

        stack![backdrop, positioned].width(Fill).height(Fill).into()
    }
}
impl App {
    /// Dropdown options menu for the active conversation shown when clicking `⋮` in the top right (1:1 with official app).
    pub(crate) fn view_header_conv_menu_overlay(&self) -> Element<'_, Message> {
        let Some(cid) = self.active_conv_id.clone() else {
            return container(space::horizontal()).into();
        };
        let conv = self
            .conversations
            .iter()
            .find(|c| c.conversation_id == cid);
        let title = conv
            .map(|c| c.title.clone())
            .unwrap_or_else(|| self.active_title.clone());
        let pinned = conv.is_some_and(|c| c.pinned);
        let has_unread = conv.is_some_and(|c| c.has_unread);

        let pal = &self.palette;
        let loc = self.locale;
        let bg_popover = pal.bg_popover;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;

        let item = |icon: Icon, label: &'static str, msg: Message| {
            button(
                row![
                    icon.view(15.5, text_primary),
                    text(label).size(13.5).color(text_primary),
                    space::horizontal(),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .on_press(msg)
            .width(Fill)
            .padding([8, 12])
            .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 10.0))
        };

        let list = column![
            item(
                Icon::Share,
                t(loc, "Share chat"),
                Message::ShareConversation(cid.clone(), title.clone()),
            ),
            item(
                if pinned { Icon::PinFilled } else { Icon::Pin },
                t(loc, if pinned { "Unpin" } else { "Pin" }),
                Message::TogglePinConversation(cid.clone(), !pinned),
            ),
            item(
                Icon::Edit,
                t(loc, "Rename"),
                Message::StartRename(cid.clone(), title),
            ),
            item(
                Icon::Unread,
                t(
                    loc,
                    if has_unread {
                        "Mark as read"
                    } else {
                        "Mark as unread"
                    }
                ),
                Message::ToggleUnreadConversation(cid.clone(), !has_unread),
            ),
            item(
                Icon::Trash,
                t(loc, "Delete"),
                Message::DeleteConversation(cid),
            ),
        ]
        .spacing(2);

        let card = popover_card(list, 204.0, bg_popover, border_subtle, pal.is_dark);
        let backdrop = mouse_area(container(space::horizontal()).width(Fill).height(Fill))
            .on_press(Message::CloseHeaderConvMenu);

        let positioned = container(row![space::horizontal(), card].width(Fill))
            .padding(Padding {
                top: 52.0,
                right: 18.0,
                bottom: 0.0,
                left: 0.0,
            })
            .width(Fill)
            .height(Fill);

        stack![backdrop, positioned].width(Fill).height(Fill).into()
    }
}
