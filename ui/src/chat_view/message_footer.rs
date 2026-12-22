#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn push_model_footer<'a>(
        &'a self,
        mut content: iced::widget::Column<'a, Message>,
        idx: usize,
        msg: &'a ChatMessage,
        is_streaming_here: bool,
        has_body: bool,
        is_last: bool,
    ) -> iced::widget::Column<'a, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let bg_thought = pal.bg_thought;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let warning = pal.warning;
                if !msg.model_files.is_empty() {
                    let mut files_col = column![].spacing(8).width(Fill);
                    for mf in &msg.model_files {
                        let fname = if !mf.name.trim().is_empty() {
                            mf.name.trim().to_string()
                        } else {
                            t(loc, "Attachment").to_string()
                        };
                        let ext_badge = std::path::Path::new(&fname)
                            .extension()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_ascii_uppercase())
                            .filter(|s| !s.is_empty() && s.len() <= 5)
                            .unwrap_or_else(|| {
                                if mf.mime_type.to_ascii_lowercase().contains("pdf") {
                                    "PDF".to_string()
                                } else {
                                    "FILE".to_string()
                                }
                            });
                        let is_pdf = ext_badge == "PDF";
                        let badge_bg = if is_pdf {
                            Color::from_rgb(0.84, 0.22, 0.22)
                        } else {
                            accent
                        };
                        let file_url = mf.url.clone();
                        let open_name = fname.clone();
                        let save_name = fname.clone();

                        let mut file_row = row![
                            container(
                                text(ext_badge.clone())
                                    .size(10.5)
                                    .font(font_semibold())
                                    .color(Color::WHITE),
                            )
                            .padding([4, 7])
                            .style(move |_| container::Style {
                                background: Some(Background::Color(badge_bg)),
                                border: Border {
                                    radius: 6.0.into(),
                                    ..Border::default()
                                },
                                ..container::Style::default()
                            }),
                            column![
                                text(truncate_single_line(&fname, 44))
                                    .size(13.5)
                                    .font(font_medium())
                                    .color(text_primary),
                                text(ext_badge).size(11.0).color(text_muted),
                            ]
                            .spacing(1),
                            space::horizontal(),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center);

                        if !file_url.is_empty() {
                            file_row = file_row
                                .push(
                                    button(
                                        text(t(loc, "Open"))
                                            .size(12.5)
                                            .font(font_medium())
                                            .color(text_primary),
                                    )
                                    .on_press(Message::OpenModelFile {
                                        name: open_name,
                                        url: file_url.clone(),
                                    })
                                    .padding([6, 12])
                                    .style(move |_, status| {
                                        ghost_btn_style(status, bg_hover, text_primary, 10.0)
                                    }),
                                )
                                .push(
                                    button(
                                        text(t(loc, "Save to Downloads"))
                                            .size(12.5)
                                            .font(font_medium())
                                            .color(accent),
                                    )
                                    .on_press(Message::SaveModelFileToDownloads {
                                        name: save_name,
                                        url: file_url,
                                    })
                                    .padding([6, 12])
                                    .style(move |_, status| {
                                        ghost_btn_style(status, accent_soft, accent, 10.0)
                                    }),
                                );
                        }

                        files_col = files_col.push(
                            container(file_row)
                                .padding([10, 14])
                                .max_width(520.0)
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(bg_thought)),
                                    border: Border {
                                        radius: 14.0.into(),
                                        width: 1.0,
                                        color: border_subtle,
                                    },
                                    ..container::Style::default()
                                }),
                        );
                    }
                    content = content.push(files_col);
                }

                if !msg.segment_breaks.is_empty() && !is_streaming_here {
                    content = content.push(
                        row![
                            container(space::horizontal())
                                .width(Fill)
                                .height(Length::Fixed(1.0))
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(border_subtle)),
                                    ..container::Style::default()
                                }),
                            text(t(loc, "Response segment"))
                                .size(11.0)
                                .color(text_muted),
                            container(space::horizontal())
                                .width(Fill)
                                .height(Length::Fixed(1.0))
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(border_subtle)),
                                    ..container::Style::default()
                                }),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .width(Fill),
                    );
                }

                if !msg.collapsed_browsers.is_empty() {
                    let browser_count = msg.collapsed_browsers.len();
                    let label = if browser_count == 1 {
                        t(loc, "Browser activity").to_string()
                    } else {
                        format!("{} ({browser_count})", t(loc, "Browser activity"))
                    };
                    content = content.push(
                        container(
                            row![
                                Icon::Research.view(13.0, accent),
                                text(label).size(12.0).font(font_medium()).color(text_secondary),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center),
                        )
                        .padding([5, 11])
                        .style(move |_| container::Style {
                            background: Some(Background::Color(bg_thought)),
                            border: Border {
                                radius: 10.0.into(),
                                width: 1.0,
                                color: border_subtle,
                            },
                            ..container::Style::default()
                        }),
                    );
                }

                if msg.memory_saved && !is_streaming_here {
                    content = content.push(
                        container(
                            row![
                                Icon::Sparkle.view(12.5, accent),
                                text(t(loc, "Saved to memory"))
                                    .size(11.5)
                                    .font(font_medium())
                                    .color(accent),
                            ]
                            .spacing(5)
                            .align_y(Alignment::Center),
                        )
                        .padding([4, 10])
                        .style(move |_| container::Style {
                            background: Some(Background::Color(accent_soft)),
                            border: Border {
                                radius: 10.0.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        }),
                    );
                }

                if msg.aborted && !is_streaming_here {
                    let aborted_badge = container(
                        row![
                            Icon::Stop.view(12.5, warning),
                            text(t(loc, "Response generation was stopped"))
                                .size(12.0)
                                .font(font_medium())
                                .color(warning),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([5, 11])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_thought)),
                        border: Border {
                            radius: 10.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    });
                    content = content.push(aborted_badge);
                }

                if !is_streaming_here && (has_body || msg.aborted) {
                    let fb = self.message_feedback.get(&idx).copied();
                    let up_active = fb == Some(true);
                    let down_active = fb == Some(false);
                    let mut actions = row![
                        button(
                            container(
                                Icon::ThumbsUp
                                    .view(14.5, if up_active { accent } else { text_secondary })
                            )
                            .center(Fill),
                        )
                        .on_press(Message::SendFeedback(idx, true))
                        .width(Length::Fixed(28.0))
                        .height(Length::Fixed(28.0))
                        .style(move |_, status| {
                            ghost_btn_style(
                                status,
                                bg_hover,
                                if up_active { accent } else { text_secondary },
                                14.0,
                            )
                        }),
                        button(
                            container(
                                Icon::ThumbsDown
                                    .view(14.5, if down_active { accent } else { text_secondary })
                            )
                            .center(Fill),
                        )
                        .on_press(Message::SendFeedback(idx, false))
                        .width(Length::Fixed(28.0))
                        .height(Length::Fixed(28.0))
                        .style(move |_, status| {
                            ghost_btn_style(
                                status,
                                bg_hover,
                                if down_active { accent } else { text_secondary },
                                14.0,
                            )
                        }),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .width(Fill);

                    if !msg.raw_text.is_empty() {
                        actions = actions.push(
                            button(
                                row![
                                    Icon::Copy.view(13.0, text_secondary),
                                    text(t(loc, "Copy")).size(12).color(text_secondary),
                                ]
                                .spacing(5)
                                .align_y(Alignment::Center),
                            )
                            .on_press(Message::CopyChatItem(idx))
                            .padding([4, 10])
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, text_secondary, 8.0)
                            }),
                        );
                    }

                    if let Some(cid) = &self.active_conv_id {
                        actions = actions.push(
                            button(
                                row![
                                    Icon::Share.view(13.0, text_secondary),
                                    text(t(loc, "Share")).size(12).color(text_secondary),
                                ]
                                .spacing(5)
                                .align_y(Alignment::Center),
                            )
                            .on_press(Message::ShareConversation(
                                cid.clone(),
                                self.active_title.clone(),
                            ))
                            .padding([4, 10])
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, text_secondary, 8.0)
                            }),
                        );
                        if !self.temporary_chat {
                            let is_branching = self.branching_msg_idx == Some(idx);
                            let branch_content: Element<'_, Message> = if is_branching {
                                crate::loading::inline_button(
                                    pal,
                                    self.loading_phase,
                                    t(loc, "Branching..."),
                                    12.0,
                                    accent,
                                )
                            } else {
                                row![
                                    Icon::Branch.view(13.0, text_secondary),
                                    text(t(loc, "Branch")).size(12).color(text_secondary),
                                ]
                                .spacing(5)
                                .align_y(Alignment::Center)
                                .into()
                            };
                            let mut branch_btn = button(branch_content)
                            .padding([4, 10])
                            .style(move |_, status| {
                                ghost_btn_style(
                                    status,
                                    bg_hover,
                                    if is_branching { accent } else { text_secondary },
                                    8.0,
                                )
                            });
                            if self.branching_msg_idx.is_none() {
                                branch_btn = branch_btn.on_press(Message::BranchConversation(idx));
                            }
                            actions = actions.push(branch_btn);
                        }
                    }

                    if is_last {
                        actions = actions.push(
                            button(
                                row![
                                    Icon::Refresh.view(13.0, text_secondary),
                                    text(t(loc, "Regenerate")).size(12).color(text_secondary),
                                ]
                                .spacing(5)
                                .align_y(Alignment::Center),
                            )
                            .on_press(Message::RegenerateLast)
                            .padding([4, 10])
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, text_secondary, 8.0)
                            }),
                        );
                    }

                    actions = actions.push(
                        button(
                            row![
                                Icon::MoreVert.view(13.0, text_secondary),
                                text(t(loc, "Debug information")).size(12).color(text_secondary),
                            ]
                            .spacing(4)
                            .align_y(Alignment::Center),
                        )
                        .on_press(Message::OpenDebugInfo(idx))
                        .padding([4, 9])
                        .style(move |_, status| {
                            ghost_btn_style(status, bg_hover, text_secondary, 8.0)
                        }),
                    );

                    let model_label = msg.display_model_label();
                    if !model_label.is_empty() {
                        actions = actions.push(space::horizontal()).push(
                            text(model_label)
                                .size(11.5)
                                .color(text_muted),
                        );
                    }
                    content = content.push(actions);
                }

        content
    }
}
