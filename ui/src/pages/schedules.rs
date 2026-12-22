#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    /// Schedules view (1:1 with official app): `Schedules` + right filter pill + single rounded input bar + `Active`/`Recommended` grouped cards.
    pub(crate) fn view_schedules(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let is_dark = pal.is_dark;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let danger = pal.danger;

        let next_filter = match self.sched_filter.as_str() {
            "all" => "active",
            "active" => "paused",
            _ => "all",
        };
        let filter_label = match self.sched_filter.as_str() {
            "active" => t(loc, "Active"),
            "paused" => t(loc, "Paused"),
            _ => t(loc, "All"),
        };
        let filter_active = self.sched_filter != "all";

        let header = row![
            text(t(loc, "Schedules"))
                .size(26)
                .font(font_semibold())
                .color(text_strong),
            space::horizontal(),
            button(
                row![
                    Icon::Filter.view(14.5, if filter_active { accent } else { text_primary }),
                    text(filter_label)
                        .size(13)
                        .font(font_medium())
                        .color(if filter_active { accent } else { text_primary }),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(Message::SetSchedFilter(next_filter.into()))
            .padding([6, 13])
            .style(move |_, status| {
                let h = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if filter_active {
                        accent_soft
                    } else if h {
                        bg_hover
                    } else {
                        bg_composer
                    })),
                    text_color: text_primary,
                    border: Border {
                        radius: 16.0.into(),
                        width: 1.0,
                        color: if filter_active { accent } else { border_subtle },
                    },
                    ..button::Style::default()
                }
            }),
            button(container(Icon::Refresh.view(15.0, text_secondary)).center(Fill))
                .on_press(Message::SwitchSection(ActiveSection::Schedules))
                .padding(0)
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(32.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 16.0)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        // Official 1:1 single rounded white pill input (`Describe a task`)
        let quick_in = text_input(t(loc, "Describe a task"), &self.sched_prompt_draft)
            .on_input(Message::SchedPromptChanged)
            .on_submit(Message::QuickCreateSchedule)
            .size(14.5)
            .padding([10, 8])
            .style(move |_, _| text_input::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: Border::default(),
                icon: text_muted,
                placeholder: text_muted,
                value: text_primary,
                selection: accent_soft,
            });

        let freq_short = match self.sched_type_draft.as_str() {
            "weekly" => t(loc, "Weekly"),
            "hourly" => t(loc, "Hourly"),
            _ => t(loc, "Daily"),
        };
        let opts_open = self.sched_options_open;
        let opts_btn = button(
            row![
                Icon::Clock.view(13.5, if opts_open { accent } else { text_secondary }),
                text(format!("{freq_short} {}", self.sched_time_draft))
                    .size(12)
                    .color(if opts_open { accent } else { text_secondary }),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .on_press(Message::ToggleSchedOptions)
        .padding([5, 10])
        .style(move |_, status| {
            let h = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if opts_open {
                    accent_soft
                } else if h {
                    bg_hover
                } else {
                    bg_chip
                })),
                text_color: text_secondary,
                border: Border {
                    radius: 14.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        });

        let add_bg = mix(bg_composer, accent, if is_dark { 0.30 } else { 0.22 });
        let add_bg_hover = mix(bg_composer, accent, if is_dark { 0.42 } else { 0.34 });
        let submit_btn = button(container(Icon::ArrowUp.view(16.0, text_strong)).center(Fill))
            .on_press(Message::CreateSchedule)
            .padding(0)
            .width(Length::Fixed(34.0))
            .height(Length::Fixed(34.0))
            .style(move |_, status| {
                let h = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if h { add_bg_hover } else { add_bg })),
                    text_color: text_strong,
                    border: Border {
                        radius: 17.0.into(),
                        ..Border::default()
                    },
                    ..button::Style::default()
                }
            });

        let mut create_col = column![
            row![quick_in, opts_btn, submit_btn]
                .spacing(8)
                .align_y(Alignment::Center),
        ]
        .spacing(10);

        if self.sched_options_open {
            let title_in = text_input(t(loc, "Title (optional)"), &self.sched_title_draft)
                .on_input(Message::SchedTitleChanged)
                .size(12.5)
                .padding([6, 10])
                .width(Length::FillPortion(2))
                .style(move |_, _| text_input::Style {
                    background: Background::Color(bg_chip),
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    icon: text_muted,
                    placeholder: text_muted,
                    value: text_primary,
                    selection: accent_soft,
                });
            let time_in = text_input("HH:MM", &self.sched_time_draft)
                .on_input(Message::SchedTimeChanged)
                .size(12.5)
                .padding([6, 10])
                .width(Length::Fixed(78.0))
                .style(move |_, _| text_input::Style {
                    background: Background::Color(bg_chip),
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    icon: text_muted,
                    placeholder: text_muted,
                    value: text_primary,
                    selection: accent_soft,
                });
            let freq_btn = |code: &'static str, label: &'static str| {
                let active = self.sched_type_draft == code;
                button(
                    text(label)
                        .size(12)
                        .color(if active { accent } else { text_primary }),
                )
                .on_press(Message::SchedTypeChanged(code.into()))
                .padding([5, 10])
                .style(move |_, status| {
                    let h = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if active {
                            accent_soft
                        } else if h {
                            bg_hover
                        } else {
                            bg_chip
                        })),
                        text_color: text_primary,
                        border: Border {
                            radius: 10.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                })
            };
            create_col = create_col.push(thin_divider(border_subtle)).push(
                row![
                    title_in,
                    freq_btn("daily", t(loc, "Daily")),
                    freq_btn("weekly", t(loc, "Weekly")),
                    freq_btn("hourly", t(loc, "Hourly")),
                    time_in,
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }

        let shadow_alpha = if is_dark { 0.30 } else { 0.06 };
        let create_pill = container(create_col)
            .padding(Padding {
                top: 8.0,
                right: 12.0,
                bottom: 8.0,
                left: 16.0,
            })
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_composer)),
                border: Border {
                    radius: 26.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, shadow_alpha),
                    offset: Vector::new(0.0, 3.0),
                    blur_radius: 14.0,
                },
                ..container::Style::default()
            });

        let visible_schedules: Vec<_> = self
            .schedules
            .iter()
            .filter(|s| match self.sched_filter.as_str() {
                "active" => s.enabled,
                "paused" => !s.enabled,
                _ => true,
            })
            .collect();

        // Official 1:1 `Active` single grouped card (1px dividers between items)
        let mut active_section = column![
            text(t(loc, "Active"))
                .size(13.5)
                .font(font_medium())
                .color(text_secondary),
        ]
        .spacing(8);

        if visible_schedules.is_empty() {
            if self.schedules_loading && self.schedules.is_empty() {
                active_section = active_section.push(crate::loading::schedules_list(
                    pal,
                    self.loading_phase,
                    3,
                    0.0,
                ));
            } else {
                active_section = active_section.push(
                    container(
                        text(t(
                            loc,
                            "No scheduled actions yet. Add a recommended schedule below or create your own.",
                        ))
                        .size(13)
                        .color(text_secondary),
                    )
                    .padding(20)
                    .width(Fill)
                    .style(move |_| group_card_style(bg_composer, border_subtle)),
                );
            }
        } else {
            let mut rows_col = column![].spacing(0);
            for (idx, s) in visible_schedules.iter().enumerate() {
                if idx > 0 {
                    rows_col = rows_col.push(thin_divider(border_subtle));
                }
                let schedule_label = if !s.schedule_desc.is_empty() {
                    s.schedule_desc.clone()
                } else {
                    let freq = match s.schedule_type.as_str() {
                        "weekly" => t(loc, "Weekly"),
                        "hourly" => t(loc, "Hourly"),
                        _ => t(loc, "Daily"),
                    };
                    format!("{freq} {}", s.time_of_day)
                };
                let is_running = self.running_schedule_id.as_deref() == Some(s.id.as_str());

                let run_btn_content: Element<'_, Message> = if is_running {
                    crate::loading::inline_button(
                        pal,
                        self.loading_phase,
                        t(loc, "Running..."),
                        12.0,
                        accent,
                    )
                } else {
                    row![
                        Icon::Play.view(12.0, accent),
                        text(t(loc, "Run now"))
                            .size(12)
                            .font(font_medium())
                            .color(accent),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .into()
                };
                let mut right_btns = row![
                    button(run_btn_content)
                        .on_press_maybe(
                            (!is_running).then_some(Message::RunScheduleNow(s.id.clone()))
                        )
                        .padding([5, 10])
                        .style(move |_, status| ghost_btn_style(status, accent_soft, accent, 10.0)),
                ]
                .spacing(4)
                .align_y(Alignment::Center);

                if !s.last_conversation_id.is_empty() {
                    right_btns = right_btns.push(
                        button(container(Icon::ChevronRight.view(15.0, text_secondary)).center(Fill))
                            .on_press(Message::SelectConversation(
                                s.last_conversation_id.clone(),
                                s.title.clone(),
                            ))
                            .padding(0)
                            .width(Length::Fixed(28.0))
                            .height(Length::Fixed(28.0))
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, text_primary, 14.0)
                            }),
                    );
                }
                if !s.is_remote {
                    right_btns = right_btns.push(
                        button(
                            // Describe the action that happens on click. The "Paused" key used by the filter
                            // translated as a state in English/Chinese, making active schedules read as paused.
                            text(if s.enabled {
                                t(loc, "Pause")
                            } else {
                                t(loc, "Resume")
                            })
                            .size(11.5)
                            .color(text_secondary),
                        )
                        .on_press(Message::ToggleScheduleEnabled(s.id.clone(), !s.enabled))
                        .padding([4, 8])
                        .style(move |_, status| {
                            ghost_btn_style(status, bg_hover, text_secondary, 8.0)
                        }),
                    );
                }
                right_btns = right_btns.push(
                    button(container(Icon::Trash.view(13.5, text_secondary)).center(Fill))
                        .on_press(Message::DeleteSchedule(s.id.clone()))
                        .padding(0)
                        .width(Length::Fixed(28.0))
                        .height(Length::Fixed(28.0))
                        .style(move |_, status| {
                            let h = matches!(status, button::Status::Hovered);
                            ghost_btn_style(
                                status,
                                bg_hover,
                                if h { danger } else { text_secondary },
                                14.0,
                            )
                        }),
                );

                rows_col = rows_col.push(
                    container(
                        row![
                            column![
                                text(t(loc, &s.title))
                                    .size(14.5)
                                    .font(font_medium())
                                    .color(text_strong),
                                text(schedule_label).size(12.5).color(text_secondary),
                            ]
                            .spacing(3)
                            .width(Fill),
                            right_btns,
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center),
                    )
                    .padding([14, 18])
                    .width(Fill),
                );
            }
            active_section = active_section.push(
                container(rows_col)
                    .width(Fill)
                    .style(move |_| group_card_style(bg_composer, border_subtle)),
            );
        }

        let rec_section = self.view_schedules_recommended();

        self.wrap_section_page(
            column![header, create_pill, active_section, rec_section].spacing(20),
        )
    }

}
