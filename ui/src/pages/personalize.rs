#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    /// Personalize page (1:1 with official app): top 3 tabs (`Explore` | `Connectors` | `Skills`) + title/search + clean 2-column card list.
    pub(crate) fn view_personalize(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let accent = pal.accent;
        let accent_fg = pal.accent_fg;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;

        // 1. Top 3 segmented tabs (Explore | Connectors | Skills)
        let tab_btn = |code: &'static str, label: &'static str| {
            let active = self.personalize_tab == code;
            button(
                text(label)
                    .size(13)
                    .font(if active { font_medium() } else { font_regular() })
                    .color(if active { text_strong } else { text_secondary }),
            )
            .on_press(Message::SetPersonalizeTab(code.into()))
            .padding([7, 18])
            .style(move |_, status| {
                let h = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if active {
                        bg_composer
                    } else if h {
                        bg_hover
                    } else {
                        Color::TRANSPARENT
                    })),
                    text_color: if active { text_strong } else { text_secondary },
                    border: Border {
                        radius: 16.0.into(),
                        ..Border::default()
                    },
                    shadow: if active {
                        Shadow {
                            color: Color::from_rgba(0.0, 0.0, 0.0, 0.08),
                            offset: Vector::new(0.0, 1.0),
                            blur_radius: 4.0,
                        }
                    } else {
                        Shadow::default()
                    },
                    ..button::Style::default()
                }
            })
        };

        let tabs = container(
            row![
                tab_btn("explore", t(loc, "Explore")),
                tab_btn("connectors", t(loc, "Connectors")),
                tab_btn("skills", t(loc, "Skills")),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding(4)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_chip)),
            border: Border {
                radius: 20.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });

        // 2. Header + right search bar
        let search_box = container(
            row![
                Icon::Search.view(15.0, text_muted),
                text_input(t(loc, "Search"), &self.personalize_search)
                    .on_input(Message::PersonalizeSearchChanged)
                    .size(13)
                    .padding([4, 4])
                    .style(move |_, _| text_input::Style {
                        background: Background::Color(Color::TRANSPARENT),
                        border: Border::default(),
                        icon: text_muted,
                        placeholder: text_muted,
                        value: text_primary,
                        selection: accent_soft,
                    }),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([5, 12])
        .width(Length::Fixed(220.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_composer)),
            border: Border {
                radius: 20.0.into(),
                width: 1.0,
                color: border_subtle,
            },
            ..container::Style::default()
        });

        let header = row![
            column![
                text(t(loc, "Personalize Gemini"))
                    .size(26)
                    .font(font_semibold())
                    .color(text_strong),
                text(t(
                    loc,
                    "Add apps and skills to make Gemini smarter for you.",
                ))
                .size(13)
                .color(text_secondary),
            ]
            .spacing(4)
            .width(Fill),
            search_box,
        ]
        .spacing(16)
        .align_y(Alignment::Center);

        let q = self.personalize_search.trim().to_ascii_lowercase();
        let mut page = column![container(tabs).center_x(Fill).width(Fill), header].spacing(18);

        if self.personalize_tab == "skills" {
            // Skills tab: search filter + server skill toggle cards
            let skills_card = self.view_server_skills_card(bg_composer);
            page = page.push(skills_card);
        } else if self.personalize_tab == "connectors" {
            // Connectors tab: connected local MCP servers + default Workspace connectors (2 columns)
            let mut conn_col = column![
                text(t(loc, "Local MCP & remote tools"))
                    .size(15)
                    .font(font_semibold())
                    .color(text_strong),
            ]
            .spacing(10);

            let mcp_filtered: Vec<_> = self
                .remote_status
                .mcp_servers
                .iter()
                .filter(|s| {
                    q.is_empty()
                        || s.display_name.to_ascii_lowercase().contains(&q)
                        || s.server_id.to_ascii_lowercase().contains(&q)
                })
                .collect();

            if mcp_filtered.is_empty() {
                conn_col = conn_col.push(
                    container(
                        row![
                            Icon::Laptop.view(18.0, text_secondary),
                            text(t(loc, "No local MCP servers configured. Manage remote tools in Settings."))
                            .size(13)
                            .color(text_secondary)
                            .width(Fill),
                            button(text(t(loc, "Tasks & Remote")).size(12.5).color(accent))
                                .on_press(Message::OpenSettingsModal)
                                .padding([6, 12])
                                .style(move |_, status| {
                                    ghost_btn_style(status, accent_soft, accent, 12.0)
                                }),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    )
                    .padding(16)
                    .width(Fill)
                    .style(move |_| card_style(bg_composer, border_subtle)),
                );
            } else {
                for pair in mcp_filtered.chunks(2) {
                    let mut r = row![].spacing(12).width(Fill);
                    for srv in pair {
                        let name = if !srv.display_name.is_empty() {
                            srv.display_name.as_str()
                        } else {
                            srv.server_id.as_str()
                        };
                        r = r.push(
                            container(
                                row![
                                    container(Icon::Laptop.view(17.0, accent))
                                        .width(Length::Fixed(38.0))
                                        .height(Length::Fixed(38.0))
                                        .center(Length::Fixed(38.0))
                                        .style(move |_| container::Style {
                                            background: Some(Background::Color(accent_soft)),
                                            border: Border {
                                                radius: 19.0.into(),
                                                ..Border::default()
                                            },
                                            ..container::Style::default()
                                        }),
                                    column![
                                        text(name)
                                            .size(14)
                                            .font(font_semibold())
                                            .color(text_strong),
                                        text(t(loc, "Local MCP server"))
                                            .size(12)
                                            .color(text_secondary),
                                    ]
                                    .spacing(2)
                                    .width(Fill),
                                    container(
                                        text("MCP")
                                            .size(11)
                                            .font(font_medium())
                                            .color(text_secondary),
                                    )
                                    .padding([3, 8])
                                    .style(move |_| container::Style {
                                        background: Some(Background::Color(bg_chip)),
                                        border: Border {
                                            radius: 10.0.into(),
                                            ..Border::default()
                                        },
                                        ..container::Style::default()
                                    }),
                                ]
                                .spacing(12)
                                .align_y(Alignment::Center),
                            )
                            .padding([12, 14])
                            .width(Fill)
                            .style(move |_| card_style(bg_composer, border_subtle)),
                        );
                    }
                    if pair.len() == 1 {
                        r = r.push(space::horizontal().width(Fill));
                    }
                    conn_col = conn_col.push(r);
                }
            }
            page = page.push(conn_col);
        } else {
            // Explore tab: official 2-column `Daily tools` + Personal intelligence + Saved instructions + server skills preview
            let everyday = [
                ("Google Drive", "Search & summarize Drive files", Icon::Drive),
                ("Gmail", "Search emails & draft replies", Icon::Sparkle),
                ("Google Calendar", "View & create calendar events", Icon::Clock),
                ("YouTube", "Search videos & summarize content", Icon::Video),
            ];
            let filtered_tools: Vec<_> = everyday
                .iter()
                .filter(|(n, d, _)| {
                    q.is_empty()
                        || n.to_ascii_lowercase().contains(&q)
                        || t(loc, d).to_ascii_lowercase().contains(&q)
                })
                .collect();

            if !filtered_tools.is_empty() {
                let mut tools_col = column![
                    text(t(loc, "Everyday tools"))
                        .size(15)
                        .font(font_semibold())
                        .color(text_strong),
                ]
                .spacing(10);
                for pair in filtered_tools.chunks(2) {
                    let mut r = row![].spacing(12).width(Fill);
                    for (name, desc, icon) in pair {
                        let mention_target = (*name).to_string();
                        r = r.push(
                            container(
                                row![
                                    container(icon.view(18.0, accent))
                                        .width(Length::Fixed(40.0))
                                        .height(Length::Fixed(40.0))
                                        .center(Length::Fixed(40.0))
                                        .style(move |_| container::Style {
                                            background: Some(Background::Color(bg_chip)),
                                            border: Border {
                                                radius: 20.0.into(),
                                                ..Border::default()
                                            },
                                            ..container::Style::default()
                                        }),
                                    column![
                                        text(*name)
                                            .size(14)
                                            .font(font_semibold())
                                            .color(text_strong),
                                        text(t(loc, desc)).size(12).color(text_secondary),
                                    ]
                                    .spacing(2)
                                    .width(Fill),
                                    button(container(Icon::Plus.view(15.0, text_primary)).center(Fill))
                                        .on_press(Message::StartFeaturePrompt(
                                            0,
                                            format!("@{mention_target} "),
                                        ))
                                        .padding(0)
                                        .width(Length::Fixed(32.0))
                                        .height(Length::Fixed(32.0))
                                        .style(move |_, status| {
                                            let h = matches!(status, button::Status::Hovered);
                                            button::Style {
                                                background: Some(Background::Color(if h {
                                                    bg_hover
                                                } else {
                                                    bg_chip
                                                })),
                                                text_color: text_primary,
                                                border: Border {
                                                    radius: 16.0.into(),
                                                    ..Border::default()
                                                },
                                                ..button::Style::default()
                                            }
                                        }),
                                ]
                                .spacing(12)
                                .align_y(Alignment::Center),
                            )
                            .padding([12, 14])
                            .width(Fill)
                            .style(move |_| card_style(bg_composer, border_subtle)),
                        );
                    }
                    if pair.len() == 1 {
                        r = r.push(space::horizontal().width(Fill));
                    }
                    tools_col = tools_col.push(r);
                }
                page = page.push(tools_col);
            }

            let pi_on = self.personal_intelligence;
            let pi_card = container(
                row![
                    column![
                        row![
                            text(t(loc, "Personal Intelligence"))
                                .size(15)
                                .font(font_semibold())
                                .color(text_strong),
                            container(text("Labs").size(11).font(font_medium()).color(accent))
                                .padding([2, 8])
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(accent_soft)),
                                    border: Border {
                                        radius: 8.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        text(t(
                            loc,
                            "Use past conversation context and preferences for more personalized answers.",
                        ))
                        .size(12.5)
                        .color(text_secondary),
                    ]
                    .spacing(4)
                    .width(Fill),
                    button(
                        text(if pi_on {
                            t(loc, "On")
                        } else {
                            t(loc, "Off")
                        })
                        .size(12.5)
                        .font(font_medium())
                        .color(if pi_on { accent_fg } else { text_primary }),
                    )
                    .on_press(Message::TogglePersonalIntelligence)
                    .padding([7, 16])
                    .style(move |_, status| {
                        let h = matches!(status, button::Status::Hovered);
                        button::Style {
                            background: Some(Background::Color(if pi_on {
                                accent
                            } else if h {
                                bg_hover
                            } else {
                                bg_chip
                            })),
                            text_color: if pi_on { accent_fg } else { text_primary },
                            border: Border {
                                radius: 14.0.into(),
                                width: if pi_on { 0.0 } else { 1.0 },
                                color: border_subtle,
                            },
                            ..button::Style::default()
                        }
                    }),
                ]
                .spacing(14)
                .align_y(Alignment::Center),
            )
            .padding(16)
            .width(Fill)
            .style(move |_| card_style(bg_composer, border_subtle));

            let inst_input = text_input(
                t(
                    loc,
                    "Enter preferences and response style for Gemini to remember (e.g. always reply in concise bullets)",
                ),
                &self.custom_instructions_draft,
            )
            .on_input(Message::CustomInstructionsChanged)
            .on_submit(Message::SaveCustomInstructions)
            .size(13.5)
            .padding([11, 14])
            .style(move |_, _| text_input::Style {
                background: Background::Color(bg_chip),
                border: Border {
                    radius: 12.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                icon: text_muted,
                placeholder: text_muted,
                value: text_primary,
                selection: accent_soft,
            });

            let inst_card = container(
                column![
                    text(t(loc, "Saved info & instructions for Gemini"))
                        .size(15)
                        .font(font_semibold())
                        .color(text_strong),
                    text(t(
                        loc,
                        "Instructions are saved locally and can also be referenced with `@user-instructions`.",
                    ))
                    .size(12.5)
                    .color(text_secondary),
                    inst_input,
                    row![
                        space::horizontal(),
                        button(
                            text(t(loc, "Save instructions"))
                                .size(13)
                                .font(font_medium())
                                .color(accent_fg),
                        )
                        .on_press(Message::SaveCustomInstructions)
                        .padding([8, 16])
                        .style(move |_, _| button::Style {
                            background: Some(Background::Color(accent)),
                            text_color: accent_fg,
                            border: Border {
                                radius: 12.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }),
                    ],
                ]
                .spacing(10),
            )
            .padding(16)
            .width(Fill)
            .style(move |_| card_style(bg_composer, border_subtle));

            page = page.push(pi_card).push(inst_card);
        }

        self.wrap_section_page(page)
    }

}
