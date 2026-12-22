#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_settings_prefs_card(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;

        // Preferences card (manual/auto theme switch + language + personal intelligence)
        let theme_seg = |m: ThemeMode| {
            let active = self.theme_mode == m;
            button(
                text(m.label_for(loc))
                    .size(12)
                    .font(if active { font_medium() } else { font_regular() })
                    .color(if active { accent } else { text_primary }),
            )
            .on_press(Message::SetThemeMode(m))
            .padding([5, 11])
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if active {
                        accent_soft
                    } else if hovered {
                        bg_hover
                    } else {
                        bg_composer
                    })),
                    text_color: if active { accent } else { text_primary },
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: if active { accent } else { border_subtle },
                    },
                    ..button::Style::default()
                }
            })
        };

        let lang_seg = |pref: LanguagePref| {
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
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if active {
                        accent_soft
                    } else if hovered {
                        bg_hover
                    } else {
                        bg_composer
                    })),
                    text_color: if active { accent } else { text_primary },
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: if active { accent } else { border_subtle },
                    },
                    ..button::Style::default()
                }
            })
        };

        let pi_on = self.personal_intelligence;
        let pi_btn = button(
            text(if pi_on { t(loc, "On") } else { t(loc, "Off") })
                .size(12)
                .font(font_medium())
                .color(if pi_on { accent } else { text_secondary }),
        )
        .on_press(Message::TogglePersonalIntelligence)
        .padding([4, 12])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if pi_on {
                    accent_soft
                } else if hovered {
                    bg_hover
                } else {
                    bg_composer
                })),
                text_color: if pi_on { accent } else { text_secondary },
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: if pi_on { accent } else { border_subtle },
                },
                ..button::Style::default()
            }
        });

        let tray_on = self.close_to_tray;
        let tray_btn = button(
            text(if tray_on { t(loc, "On") } else { t(loc, "Off") })
                .size(12)
                .font(font_medium())
                .color(if tray_on { accent } else { text_secondary }),
        )
        .on_press(Message::ToggleCloseToTray)
        .padding([4, 12])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if tray_on {
                    accent_soft
                } else if hovered {
                    bg_hover
                } else {
                    bg_composer
                })),
                text_color: if tray_on { accent } else { text_secondary },
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: if tray_on { accent } else { border_subtle },
                },
                ..button::Style::default()
            }
        });

        let task_on = self.start_in_task_mode;
        let task_btn = button(
            text(if task_on { t(loc, "On") } else { t(loc, "Off") })
                .size(12)
                .font(font_medium())
                .color(if task_on { accent } else { text_secondary }),
        )
        .on_press(Message::ToggleStartInTaskMode)
        .padding([4, 12])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if task_on {
                    accent_soft
                } else if hovered {
                    bg_hover
                } else {
                    bg_composer
                })),
                text_color: if task_on { accent } else { text_secondary },
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: if task_on { accent } else { border_subtle },
                },
                ..button::Style::default()
            }
        });

        let folder_mode_on = self.subagent_folder_mode;
        let folder_mode_btn = button(
            text(if folder_mode_on {
                t(loc, "On")
            } else {
                t(loc, "Off")
            })
            .size(12)
            .font(font_medium())
            .color(if folder_mode_on { accent } else { text_secondary }),
        )
        .on_press(Message::ToggleSubagentFolderMode)
        .padding([4, 12])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if folder_mode_on {
                    accent_soft
                } else if hovered {
                    bg_hover
                } else {
                    bg_composer
                })),
                text_color: if folder_mode_on { accent } else { text_secondary },
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: if folder_mode_on { accent } else { border_subtle },
                },
                ..button::Style::default()
            }
        });

        let auto_approve_on = self.auto_approve_confirmations;
        let auto_approve_btn = button(
            text(if auto_approve_on {
                t(loc, "On")
            } else {
                t(loc, "Off")
            })
            .size(12)
            .font(font_medium())
            .color(if auto_approve_on { accent } else { text_secondary }),
        )
        .on_press(Message::ToggleAutoApproveConfirmations)
        .padding([4, 12])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if auto_approve_on {
                    accent_soft
                } else if hovered {
                    bg_hover
                } else {
                    bg_composer
                })),
                text_color: if auto_approve_on { accent } else { text_secondary },
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: if auto_approve_on { accent } else { border_subtle },
                },
                ..button::Style::default()
            }
        });

        let default_notify_on = self.chat_notify.default_enabled;
        let default_notify_btn = button(
            text(if default_notify_on {
                t(loc, "On")
            } else {
                t(loc, "Off")
            })
            .size(12)
            .font(font_medium())
            .color(if default_notify_on { accent } else { text_secondary }),
        )
        .on_press(Message::ToggleDefaultChatNotify)
        .padding([4, 12])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if default_notify_on {
                    accent_soft
                } else if hovered {
                    bg_hover
                } else {
                    bg_composer
                })),
                text_color: if default_notify_on { accent } else { text_secondary },
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: if default_notify_on { accent } else { border_subtle },
                },
                ..button::Style::default()
            }
        });

        let auto_bind_on = self.auto_bind_subagents_to_pc;
        let auto_bind_btn = button(
            text(if auto_bind_on {
                t(loc, "On")
            } else {
                t(loc, "Off")
            })
            .size(12)
            .font(font_medium())
            .color(if auto_bind_on { accent } else { text_secondary }),
        )
        .on_press(Message::ToggleAutoBindSubagentsToPC)
        .padding([4, 12])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if auto_bind_on {
                    accent_soft
                } else if hovered {
                    bg_hover
                } else {
                    bg_composer
                })),
                text_color: if auto_bind_on { accent } else { text_secondary },
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: if auto_bind_on { accent } else { border_subtle },
                },
                ..button::Style::default()
            }
        });

        let prefs_card = container(
            column![
                row![
                    text(t(loc, "Appearance"))
                        .size(13)
                        .font(font_medium())
                        .color(text_strong),
                    space::horizontal(),
                    row![
                        theme_seg(ThemeMode::System),
                        theme_seg(ThemeMode::Light),
                        theme_seg(ThemeMode::Dark),
                    ]
                    .spacing(5),
                ]
                .align_y(Alignment::Center),
                row![
                    text(t(loc, "Language"))
                        .size(13)
                        .font(font_medium())
                        .color(text_strong),
                    space::horizontal(),
                    LanguagePref::ALL
                        .into_iter()
                        .fold(row![].spacing(4), |r, pref| r.push(lang_seg(pref))),
                ]
                .align_y(Alignment::Center),
                row![
                    column![
                        text(t(loc, "Minimize to system tray on close"))
                            .size(13)
                            .font(font_medium())
                            .color(text_strong),
                        text(t(
                            loc,
                            "Keep running in the system tray when closing the window.",
                        ))
                        .size(11.5)
                        .color(text_muted),
                    ]
                    .spacing(2)
                    .width(Fill),
                    tray_btn,
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    column![
                        text(t(loc, "Start in Task mode"))
                            .size(13)
                            .font(font_medium())
                            .color(text_strong),
                        text(t(
                            loc,
                            "Open the app and new chats in Task mode.",
                        ))
                        .size(11.5)
                        .color(text_muted),
                    ]
                    .spacing(2)
                    .width(Fill),
                    task_btn,
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    column![
                        text(t(loc, "Chat notifications by default"))
                            .size(13)
                            .font(font_medium())
                            .color(text_strong),
                        text(t(
                            loc,
                            "Notify when a chat finishes or requires approval (if auto-approve is off).",
                        ))
                        .size(11.5)
                        .color(text_muted),
                    ]
                    .spacing(2)
                    .width(Fill),
                    default_notify_btn,
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    column![
                        text(t(loc, "Subagent folders"))
                            .size(13)
                            .font(font_medium())
                            .color(text_strong),
                        text(t(
                            loc,
                            "Group subagents under their parent task chat as collapsible folders.",
                        ))
                        .size(11.5)
                        .color(text_muted),
                    ]
                    .spacing(2)
                    .width(Fill),
                    folder_mode_btn,
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    column![
                        text(t(loc, "Auto-approve confirmations"))
                            .size(13)
                            .font(font_medium())
                            .color(text_strong),
                        text(t(
                            loc,
                            "Automatically approve confirmation cards such as network command execution.",
                        ))
                        .size(11.5)
                        .color(text_muted),
                    ]
                    .spacing(2)
                    .width(Fill),
                    auto_approve_btn,
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    column![
                        text(t(loc, "Auto-connect PC to subagents"))
                            .size(13)
                            .font(font_medium())
                            .color(text_strong),
                        text(t(
                            loc,
                            "Automatically send a local PC connection message in task mode when a new subagent is created.",
                        ))
                        .size(11.5)
                        .color(text_muted),
                    ]
                    .spacing(2)
                    .width(Fill),
                    auto_bind_btn,
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    column![
                        text(t(loc, "Personal Intelligence (Labs)"))
                            .size(13)
                            .font(font_medium())
                            .color(text_strong),
                        text(t(
                            loc,
                            "Automatically use your activity and workspace context in responses.",
                        ))
                        .size(11.5)
                        .color(text_muted),
                    ]
                    .spacing(2)
                    .width(Fill),
                    pi_btn,
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    row![
                        Icon::Gem.view(15.0, accent),
                        column![
                            text("Gems")
                                .size(13)
                                .font(font_medium())
                                .color(text_strong),
                            text(t(
                                loc,
                                "While Gems transition to Skills, you can access Gems here.",
                            ))
                            .size(11.5)
                            .color(text_muted),
                        ]
                        .spacing(2),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .width(Fill),
                    button(
                        text(t(loc, "Open"))
                            .size(12)
                            .font(font_medium())
                            .color(accent),
                    )
                    .on_press(Message::OpenGemsFromSettings)
                    .padding([4, 12])
                    .style(move |_, status| {
                        let hovered = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if hovered {
                                bg_hover
                            } else {
                                accent_soft
                            })),
                            text_color: accent,
                            border: Border {
                                radius: 10.0.into(),
                                width: 1.0,
                                color: accent,
                            },
                            ..button::Style::default()
                        }
                    }),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            ]
            .spacing(10),
        )
        .padding(14)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_chip)),
            border: Border {
                radius: 14.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });

        prefs_card.into()
    }
}
