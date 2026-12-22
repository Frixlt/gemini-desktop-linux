#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_sidebar_conversations(&self) -> (Element<'_, Message>, Element<'_, Message>) {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;

        // 4. All conversations section (header + filter popover + pinned top / chats & tasks merged + unread blue dot)
        let filter_active = self.conv_filter != ConvFilter::All;
        let conv_header = container(
            row![
                text(t(loc, self.conv_filter.label()))
                    .size(11.5)
                    .font(font_medium())
                    .color(if filter_active { accent } else { text_muted }),
                space::horizontal(),
                button(
                    container(
                        Icon::Filter.view(
                            16.0,
                            if filter_active || self.filter_menu_open {
                                accent
                            } else {
                                text_primary
                            },
                        )
                    )
                    .center(Fill),
                )
                .on_press(Message::ToggleFilterMenu)
                .padding(0)
                .width(Length::Fixed(26.0))
                .height(Length::Fixed(26.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 13.0)),
            ]
            .align_y(Alignment::Center),
        )
        .padding(Padding {
            top: 12.0,
            right: 4.0,
            bottom: 4.0,
            left: 10.0,
        });

        let filtered = self.filtered_conversations();

        let mut conv_col = column![].spacing(1).padding(Padding {
            top: 0.0,
            right: 0.0,
            bottom: 12.0,
            left: 0.0,
        });
        if filtered.is_empty() {
            if self.conversations_loading && self.conversations.is_empty() {
                conv_col = conv_col.push(crate::loading::sidebar_conversations(
                    pal,
                    self.loading_phase,
                ));
            } else {
                conv_col = conv_col.push(
                    container(
                        text(t(loc, "No conversations to show"))
                            .size(12)
                            .color(text_muted),
                    )
                    .padding([12, 10]),
                );
            }
        } else {
            if self.subagent_folder_mode {
                let (parents, children_by_parent, orphans) =
                    group_subagents_into_folders(&filtered);
                for p in parents {
                    let kids = children_by_parent.get(p.conversation_id.as_str());
                    let kid_count = kids.map(|v| v.len()).filter(|&n| n > 0);
                    let active_subagents = kids
                        .map(|v| {
                            v.iter()
                                .filter(|kid| {
                                    self.is_conv_summary_in_progress(kid) || kid.is_state_running()
                                })
                                .count()
                        })
                        .unwrap_or(0);
                    let child_needs_approval = kids
                        .map(|v| v.iter().any(|kid| self.is_conv_needing_approval(kid)))
                        .unwrap_or(false);
                    conv_col = conv_col.push(self.view_conv_item_inner(
                        p,
                        kid_count,
                        active_subagents,
                        child_needs_approval,
                        false,
                    ));
                    if let Some(kids) = kids
                        && self.expanded_subagent_folders.contains(&p.conversation_id)
                    {
                        let show_all =
                            self.expanded_subagent_show_all.contains(&p.conversation_id);
                        let visible_count = if show_all {
                            kids.len()
                        } else {
                            kids.len().min(SUBAGENT_COLLAPSED_CAP)
                        };
                        for kid in kids.iter().take(visible_count) {
                            conv_col = conv_col.push(self.view_conv_item_inner(kid, None, 0, false, true));
                        }
                        if kids.len() > SUBAGENT_COLLAPSED_CAP {
                            let hidden = kids.len() - SUBAGENT_COLLAPSED_CAP;
                            let toggle_label = if show_all {
                                crate::i18n::t(loc, "Show less")
                                    .to_string()
                            } else {
                                match loc {
                                    Locale::Ru => format!("Показать ещё {hidden} (всего {})", kids.len()),
                                    Locale::Ko => crate::i18n::ko_fmt2("show_more_total", &hidden.to_string(), &kids.len().to_string()),
                                    Locale::Ja => format!("さらに {hidden} 件表示（全 {} 件）", kids.len()),
                                    Locale::Zh => format!("再显示 {hidden} 项（共 {} 项）", kids.len()),
                                    Locale::En => format!("Show {hidden} more ({} total)", kids.len()),
                                }
                            };
                            let pid_owned = p.conversation_id.clone();
                            let toggle_btn = container(
                                button(text(toggle_label).size(11.5).color(text_muted))
                                    .on_press(Message::ToggleSubagentShowAll(pid_owned))
                                    .width(Fill)
                                    .padding([4, 10])
                                    .style(move |_, status| {
                                        ghost_btn_style(status, bg_hover, text_secondary, 8.0)
                                    }),
                            )
                            .padding(Padding {
                                top: 0.0,
                                right: 0.0,
                                bottom: 2.0,
                                left: 18.0,
                            })
                            .width(Fill);
                            conv_col = conv_col.push(toggle_btn);
                        }
                    }
                }
                if !orphans.is_empty() {
                    let orphan_key = "__orphan_subagents__";
                    let expanded = self.expanded_subagent_folders.contains(orphan_key);
                    let folder_ic = if expanded {
                        Icon::FolderOpen.view(14.0, accent)
                    } else {
                        Icon::Folder.view(14.0, text_secondary)
                    };
                    let orphan_header = button(
                        row![
                            folder_ic,
                            text(t(loc, "Subagents"))
                                .size(12.5)
                                .font(font_medium())
                                .color(text_secondary),
                            space::horizontal(),
                            container(
                                text(orphans.len().to_string())
                                    .size(10.5)
                                    .font(font_medium())
                                    .color(text_muted),
                            )
                            .padding([1, 6])
                            .style(move |_| container::Style {
                                background: Some(Background::Color(bg_hover)),
                                border: Border {
                                    radius: 8.0.into(),
                                    ..Border::default()
                                },
                                ..container::Style::default()
                            }),
                        ]
                        .spacing(7)
                        .align_y(Alignment::Center)
                        .width(Fill),
                    )
                    .on_press(Message::ToggleSubagentFolder(orphan_key.to_string()))
                    .width(Fill)
                    .padding([6, 10])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_secondary, 10.0));
                    conv_col = conv_col.push(orphan_header);
                    if expanded {
                        let show_all = self.expanded_subagent_show_all.contains(orphan_key);
                        let visible_count = if show_all {
                            orphans.len()
                        } else {
                            orphans.len().min(SUBAGENT_COLLAPSED_CAP)
                        };
                        for kid in orphans.iter().take(visible_count) {
                            conv_col = conv_col.push(self.view_conv_item_inner(kid, None, 0, false, true));
                        }
                        if orphans.len() > SUBAGENT_COLLAPSED_CAP {
                            let hidden = orphans.len() - SUBAGENT_COLLAPSED_CAP;
                            let toggle_label = if show_all {
                                crate::i18n::t(loc, "Show less")
                                    .to_string()
                            } else {
                                match loc {
                                    Locale::Ru => format!("Показать ещё {hidden} (всего {})", orphans.len()),
                                    Locale::Ko => crate::i18n::ko_fmt2("show_more_total", &hidden.to_string(), &orphans.len().to_string()),
                                    Locale::Ja => format!("さらに {hidden} 件表示（全 {} 件）", orphans.len()),
                                    Locale::Zh => format!("再显示 {hidden} 项（共 {} 项）", orphans.len()),
                                    Locale::En => format!("Show {hidden} more ({} total)", orphans.len()),
                                }
                            };
                            let toggle_btn = container(
                                button(text(toggle_label).size(11.5).color(text_muted))
                                    .on_press(Message::ToggleSubagentShowAll(orphan_key.to_string()))
                                    .width(Fill)
                                    .padding([4, 10])
                                    .style(move |_, status| {
                                        ghost_btn_style(status, bg_hover, text_secondary, 8.0)
                                    }),
                            )
                            .padding(Padding {
                                top: 0.0,
                                right: 0.0,
                                bottom: 2.0,
                                left: 18.0,
                            })
                            .width(Fill);
                            conv_col = conv_col.push(toggle_btn);
                        }
                    }
                }
            } else {
                for c in filtered {
                    conv_col = conv_col.push(self.view_conv_item(c));
                }
            }
            if self.conversations_next_page_token.is_some() {
                let load_content: Element<'_, Message> = if self.loading_more_conversations {
                    crate::loading::inline_button(
                        pal,
                        self.loading_phase,
                        t(loc, "Loading..."),
                        12.0,
                        text_secondary,
                    )
                } else {
                    text(t(loc, "Load older chats"))
                        .size(12)
                        .font(font_medium())
                        .color(text_secondary)
                        .into()
                };
                conv_col = conv_col.push(
                    container(
                        button(load_content)
                            .on_press_maybe(
                                (!self.loading_more_conversations)
                                    .then_some(Message::LoadMoreConversations),
                            )
                            .width(Fill)
                            .padding([7, 10])
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, text_secondary, 12.0)
                            }),
                    )
                    .padding(Padding {
                        top: 6.0,
                        right: 0.0,
                        bottom: 4.0,
                        left: 0.0,
                    }),
                );
            }
        }

        (conv_header.into(), conv_col.into())
    }
}
