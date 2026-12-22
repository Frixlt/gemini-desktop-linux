#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_sidebar_top_header(&self) -> Element<'_, Message> {
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;

        // 1. Top header: 4-color sparkle + Gemini | magnifying glass (search) + sidebar toggle
        let brand = button(
            row![
                sparkle_color(21.0),
                text("Gemini")
                    .size(17.5)
                    .font(font_semibold())
                    .color(text_strong),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .on_press(Message::NewChat)
        .padding([4, 6])
        .style(move |_, status| ghost_btn_style(status, bg_hover, text_strong, 10.0));

        let header = row![
            brand,
            space::horizontal(),
            button(container(Icon::Search.view(17.5, text_primary)).center(Fill))
                .on_press(Message::OpenSearchModal)
                .padding(0)
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(32.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 16.0)),
            button(container(Icon::SidebarToggle.view(17.5, text_primary)).center(Fill))
                .on_press(Message::ToggleSidebar)
                .padding(0)
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(32.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 16.0)),
        ]
        .spacing(2)
        .align_y(Alignment::Center);

        let mut header_col = column![header].spacing(6).width(Fill);
        if !self.daemon_connected && !self.daemon_connecting {
            let danger = pal.danger;
            let bg_chip = pal.bg_chip;
            header_col = header_col.push(
                button(
                    row![
                        container(space::horizontal())
                            .width(Length::Fixed(7.0))
                            .height(Length::Fixed(7.0))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(danger)),
                                border: Border {
                                    radius: 4.0.into(),
                                    ..Border::default()
                                },
                                ..container::Style::default()
                            }),
                        text(t(self.locale, "Offline — click to reconnect"))
                            .size(11.5)
                            .font(font_medium())
                            .color(danger),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::RefreshAll)
                .width(Fill)
                .padding([5, 10])
                .style(move |_, status| {
                    let h = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if h { bg_hover } else { bg_chip })),
                        text_color: danger,
                        border: Border {
                            radius: 12.0.into(),
                            width: 1.0,
                            color: danger,
                        },
                        ..button::Style::default()
                    }
                }),
            );
        }
        let header = header_col;

        header.into()
    }

    pub(super) fn view_sidebar_nav_and_notebooks(&self) -> (Element<'_, Message>, Element<'_, Message>) {
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let bg_nav_active = pal.bg_nav_active;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;

        // 2. Six main navigation items (New chat / Library / Images / Scheduled / Student / More)
        let nav_row = |icon: Icon, label: &'static str, active: bool, msg: Message| {
            button(
                row![
                    icon.view(17.0, if active { text_strong } else { text_primary }),
                    text(label)
                        .size(13.5)
                        .font(if active { font_medium() } else { font_regular() })
                        .color(if active { text_strong } else { text_primary }),
                ]
                .spacing(11)
                .align_y(Alignment::Center),
            )
            .on_press(msg)
            .width(Fill)
            .padding([7, 11])
            .style(move |_, status| {
                let bg = if active {
                    Some(Background::Color(bg_nav_active))
                } else if matches!(status, button::Status::Hovered) {
                    Some(Background::Color(bg_hover))
                } else {
                    None
                };
                button::Style {
                    background: bg,
                    text_color: if active { text_strong } else { text_primary },
                    border: Border {
                        radius: 18.0.into(),
                        ..Border::default()
                    },
                    ..button::Style::default()
                }
            })
        };

        let loc = self.locale;
        let is_agent_active =
            self.active_section == ActiveSection::Chat && self.active_conv_is_monothread;
        let is_new_chat_active = self.active_section == ActiveSection::Chat
            && self.active_conv_id.is_none()
            && !self.active_conv_is_monothread;

        let new_chat_row = button(
            row![
                Icon::NewChat.view(
                    17.0,
                    if is_new_chat_active {
                        text_strong
                    } else {
                        text_primary
                    }
                ),
                text(t(loc, "New chat"))
                    .size(13.5)
                    .font(if is_new_chat_active {
                        font_medium()
                    } else {
                        font_regular()
                    })
                    .color(if is_new_chat_active {
                        text_strong
                    } else {
                        text_primary
                    }),
                space::horizontal(),
                text(if is_new_chat_active {
                    "Ctrl+Shift+O"
                } else {
                    ""
                })
                .size(11.0)
                .color(text_muted),
            ]
            .spacing(11)
            .align_y(Alignment::Center),
        )
        .on_press(Message::NewChat)
        .width(Fill)
        .padding([7, 11])
        .style(move |_, status| {
            let bg = if is_new_chat_active {
                Some(Background::Color(bg_nav_active))
            } else if matches!(status, button::Status::Hovered) {
                Some(Background::Color(bg_hover))
            } else {
                None
            };
            button::Style {
                background: bg,
                text_color: if is_new_chat_active {
                    text_strong
                } else {
                    text_primary
                },
                border: Border {
                    radius: 18.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        });

        let nav_col = column![
            nav_row(
                Icon::Sparkle,
                t(loc, "Agent"),
                is_agent_active,
                Message::OpenAgentMonothread,
            ),
            new_chat_row,
            nav_row(
                Icon::Library,
                t(loc, "Library"),
                self.active_section == ActiveSection::Library,
                Message::SwitchSection(ActiveSection::Library),
            ),
            nav_row(
                Icon::Image,
                t(loc, "Images"),
                self.active_section == ActiveSection::Images,
                Message::SwitchSection(ActiveSection::Images),
            ),
            nav_row(
                Icon::Clock,
                t(loc, "Schedules"),
                self.active_section == ActiveSection::Schedules,
                Message::SwitchSection(ActiveSection::Schedules),
            ),
            nav_row(
                Icon::School,
                t(loc, "Student"),
                self.active_section == ActiveSection::Student,
                Message::SwitchSection(ActiveSection::Student),
            ),
            nav_row(
                Icon::MoreHoriz,
                t(loc, "More"),
                self.more_menu_open
                    || matches!(
                        self.active_section,
                        ActiveSection::Personalize | ActiveSection::Videos
                    ),
                Message::ToggleMoreMenu,
            ),
        ]
        .spacing(2);

        // 3. Notebooks section
        let mut nb_col = column![
            container(
                text(t(loc, "Notebooks"))
                    .size(11.5)
                    .font(font_medium())
                    .color(text_muted),
            )
            .padding(Padding {
                top: 10.0,
                right: 10.0,
                bottom: 4.0,
                left: 10.0,
            }),
            nav_row(Icon::Plus, t(loc, "New notebook"), false, Message::NewNotebook),
        ]
        .spacing(1);

        for nb in self.notebooks.iter().take(3) {
            let nb_id = nb.id.clone();
            let active = self.active_section == ActiveSection::Notebooks
                && self.editing_notebook.id == nb.id;
            let title = truncate_single_line(
                t(loc, &nb.title),
                sidebar_text_units(self.sidebar_width, 24),
            );
            nb_col = nb_col.push(
                button(
                    row![
                        Icon::Notebook.view(15.0, text_secondary),
                        text(title)
                            .size(13)
                            .color(if active { text_strong } else { text_primary })
                            .wrapping(text::Wrapping::None),
                    ]
                    .spacing(9)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::OpenNotebook(nb_id))
                .width(Fill)
                .padding([6, 11])
                .style(move |_, status| {
                    let bg = if active {
                        Some(Background::Color(bg_nav_active))
                    } else if matches!(status, button::Status::Hovered) {
                        Some(Background::Color(bg_hover))
                    } else {
                        None
                    };
                    button::Style {
                        background: bg,
                        text_color: text_primary,
                        border: Border {
                            radius: 16.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }),
            );
        }

        nb_col = nb_col.push(nav_row(
            Icon::MoreHoriz,
            t(loc, "All notebooks"),
            self.active_section == ActiveSection::Notebooks,
            Message::SwitchSection(ActiveSection::Notebooks),
        ));

        (nav_col.into(), nb_col.into())
    }
}
