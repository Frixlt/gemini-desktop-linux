#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    /// Server skills list and enable/disable toggle card (shared by Settings modal and Personalize page).
    pub(crate) fn view_server_skills_card(&self, card_bg: Color) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;

        let mut header = row![
            text(t(loc, "Server skills"))
                .size(13.5)
                .font(font_semibold())
                .color(text_strong),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        if self.skills_loaded {
            header = header.push(
                container(
                    text(format!("{}", self.skills.len()))
                        .size(11)
                        .font(font_medium())
                        .color(accent),
                )
                .padding([2, 7])
                .style(move |_| container::Style {
                    background: Some(Background::Color(accent_soft)),
                    border: Border {
                        radius: 9.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }),
            );
        }

        let sync_btn_content: Element<'_, Message> = if self.skills_loading {
            crate::loading::inline_button(
                pal,
                self.loading_phase,
                t(loc, "Sync"),
                11.5,
                text_secondary,
            )
        } else {
            row![
                Icon::Refresh.view(12.5, text_secondary),
                text(t(loc, "Sync")).size(11.5).color(text_secondary),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .into()
        };
        header = header.push(space::horizontal()).push(
            button(sync_btn_content)
                .on_press_maybe((!self.skills_loading).then_some(Message::RefreshSkills))
                .padding([4, 9])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
        );

        let mut col = column![header].spacing(8);

        if self.skills_loading && self.skills.is_empty() {
            col = col.push(crate::loading::skills_list(pal, self.loading_phase));
        } else if self.skills.is_empty() {
            col = col.push(
                text(t(loc, "No server skills found."))
                    .size(12)
                    .color(text_muted),
            );
        } else {
            for (idx, sk) in self.skills.iter().enumerate() {
                let on = sk.enabled;
                let busy = self.toggling_skill_id.as_deref() == Some(sk.skill_id.as_str());
                let title = if sk.display_name.trim().is_empty() {
                    sk.skill_id.as_str()
                } else {
                    sk.display_name.as_str()
                };

                let mut title_row = row![
                    text(truncate_single_line(title, 34))
                        .size(13)
                        .font(font_medium())
                        .color(text_strong),
                ]
                .spacing(6)
                .align_y(Alignment::Center);

                if sk.is_shared {
                    title_row = title_row.push(
                        container(text(t(loc, "Shared")).size(10).color(accent))
                            .padding([1, 6])
                            .style(move |_| container::Style {
                                background: Some(Background::Color(accent_soft)),
                                border: Border {
                                    radius: 6.0.into(),
                                    ..Border::default()
                                },
                                ..container::Style::default()
                            }),
                    );
                }
                if sk.is_draft {
                    title_row = title_row.push(
                        container(text(t(loc, "Draft")).size(10).color(text_muted))
                            .padding([1, 6])
                            .style(move |_| container::Style {
                                background: Some(Background::Color(bg_composer)),
                                border: Border {
                                    radius: 6.0.into(),
                                    ..Border::default()
                                },
                                ..container::Style::default()
                            }),
                    );
                }

                let mut info = column![title_row].spacing(2).width(Fill);
                if !sk.description.trim().is_empty() {
                    info = info.push(
                        text(truncate_single_line(&sk.description, 88))
                            .size(11.5)
                            .color(text_muted),
                    );
                }

                let mut toggle_btn = button(
                    text(if on { t(loc, "On") } else { t(loc, "Off") })
                        .size(11.5)
                        .font(font_medium())
                        .color(if on { accent } else { text_secondary }),
                )
                .padding([4, 11])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if on {
                            accent_soft
                        } else if hovered {
                            bg_hover
                        } else {
                            bg_composer
                        })),
                        text_color: if on { accent } else { text_secondary },
                        border: Border {
                            radius: 10.0.into(),
                            width: 1.0,
                            color: if on { accent } else { border_subtle },
                        },
                        ..button::Style::default()
                    }
                });
                if !busy {
                    toggle_btn = toggle_btn.on_press(Message::ToggleSkillEnabled(idx));
                }

                col = col.push(
                    container(
                        row![info, toggle_btn]
                            .spacing(10)
                            .align_y(Alignment::Center),
                    )
                    .padding([8, 10])
                    .width(Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 10.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
                );
            }
        }

        container(col)
            .padding(14)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(card_bg)),
                border: Border {
                    radius: 14.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..container::Style::default()
            })
            .into()
    }

    /// External AI memory import and import chat history card (Gemini 1.153 ImportExternalAI).
    pub(crate) fn view_import_memory_card(&self, card_bg: Color) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let accent_fg = pal.accent_fg;
        let danger = pal.danger;

        let header = row![
            text(t(loc, "Import memory"))
                .size(13)
                .font(font_semibold())
                .color(text_strong),
            space::horizontal(),
            button(
                row![
                    Icon::Copy.view(12.5, accent),
                    text(t(loc, "Copy export prompt"))
                        .size(11.5)
                        .font(font_medium())
                        .color(accent),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press(Message::CopyImportPrompt)
            .padding([4, 10])
            .style(move |_, status| ghost_btn_style(status, accent_soft, accent, 8.0)),
            button(
                row![
                    Icon::Refresh.view(12.0, text_secondary),
                    text(t(loc, "Refresh")).size(11.5).color(text_secondary),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .on_press(Message::RefreshImports)
            .padding([4, 8])
            .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let paste_in = text_input(
            t(loc, "Paste your info here…"),
            &self.import_memory_draft,
        )
        .on_input(Message::ImportMemoryDraftChanged)
        .on_submit(Message::SubmitImportMemory)
        .size(12.5)
        .padding([7, 10])
        .width(Fill)
        .style(move |_, _| text_input::Style {
            background: Background::Color(bg_composer),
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

        let paste_row = row![
            paste_in,
            button(
                text(t(loc, "Add memory"))
                    .size(12)
                    .font(font_medium())
                    .color(accent_fg),
            )
            .on_press(Message::SubmitImportMemory)
            .padding([7, 12])
            .style(move |_, _| button::Style {
                background: Some(Background::Color(accent)),
                text_color: accent_fg,
                border: Border {
                    radius: 10.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let mut col = column![header, paste_row].spacing(10);

        col = col.push(
            text(t(loc, "Imported chats"))
                .size(12)
                .font(font_medium())
                .color(text_secondary),
        );

        if self.imports_loading {
            col = col.push(
                text(t(loc, "Loading..."))
                    .size(11.5)
                    .color(text_muted),
            );
        } else if self.import_entries.is_empty() {
            col = col.push(
                text(t(loc, "No imported chats yet."))
                    .size(11.5)
                    .color(text_muted),
            );
        } else {
            for entry in &self.import_entries {
                let busy = self.deleting_import_id.as_deref() == Some(entry.id.as_str());
                let meta = format!(
                    "{} · {} chats",
                    entry.status_label, entry.conversation_count
                );
                let mut del_btn = button(
                    text(t(loc, "Delete"))
                        .size(11.5)
                        .color(if busy { text_muted } else { danger }),
                )
                .padding([3, 8])
                .style(move |_, status| ghost_btn_style(status, bg_hover, danger, 8.0));
                if !busy {
                    del_btn = del_btn.on_press(Message::DeleteImport(entry.id.clone()));
                }
                col = col.push(
                    container(
                        row![
                            column![
                                text(truncate_single_line(&entry.id, 34))
                                    .size(12)
                                    .font(font_medium())
                                    .color(text_strong),
                                text(meta).size(11).color(text_muted),
                            ]
                            .spacing(2)
                            .width(Fill),
                            del_btn,
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding([7, 10])
                    .width(Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 10.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
                );
            }
        }

        container(col)
            .padding(14)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(card_bg)),
                border: Border {
                    radius: 14.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..container::Style::default()
            })
            .into()
    }

}
