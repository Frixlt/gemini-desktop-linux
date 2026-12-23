#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_model_body<'a>(
        &'a self,
        mut content: iced::widget::Column<'a, Message>,
        idx: usize,
        msg: &'a ChatMessage,
        is_streaming_here: bool,
        live_tool_running: bool,
        visible_tools_empty: bool,
        is_last: bool,
    ) -> (iced::widget::Column<'a, Message>, bool) {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let bg_thought = pal.bg_thought;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
                let has_body = !msg.raw_text.is_empty()
                    || !msg.generated_images.is_empty()
                    || !msg.artifacts.is_empty()
                    || msg.follow_up.is_some()
                    || msg.elicitations.is_some()
                    || msg.confirmation_request.is_some();

                if !has_body && is_streaming_here {
                    let waiting_msg = if live_tool_running || !visible_tools_empty {
                        t(loc, "Summarizing remote PC results...")
                    } else {
                        t(loc, "Thinking...")
                    };
                    content = content.push(crate::loading::inline(
                        pal,
                        self.loading_phase,
                        waiting_msg,
                        14.0,
                        text_secondary,
                    ));
                } else if has_body {
                    if !msg.raw_text.is_empty()
                        || !msg.generated_images.is_empty()
                        || !msg.artifacts.is_empty()
                    {
                        let md_view = markdown_view::view(
                            &msg.markdown,
                            self.palette.markdown_settings(),
                            &self.palette,
                            loc,
                            markdown_view::RenderContext {
                                message_idx: idx,
                                copy_target: markdown_view::CopyTarget::Message(idx),
                                generated_images: &msg.generated_images,
                                artifacts: &msg.artifacts,
                                artifact_metas: &msg.artifact_metas,
                                image_cache: &self.library_image_cache,
                                failed_images: &self.failed_image_keys,
                                inflight_images: &self.inflight_image_keys,
                                loading_phase: self.loading_phase,
                            },
                        );
                        content = content.push(md_view);
                    }

                    if let Some(conf) = &msg.confirmation_request
                        && !(conf.description.trim().is_empty()
                            && conf.command.trim().is_empty()
                            && (conf.title.trim().is_empty()
                                || conf.title.eq_ignore_ascii_case("Action confirmation")
                                || msg.tool_activities.iter().any(|a| a.policy_blocked)))
                    {
                        let interactive = is_last && !is_streaming_here;
                        let title_str = if conf.title.trim().is_empty() {
                            t(loc, "Action confirmation").to_string()
                        } else {
                            conf.title.clone()
                        };
                        let is_collapsed_history =
                            !interactive && !self.expanded_confirmation_msgs.contains(&idx);
                        if is_collapsed_history {
                            let pill = button(
                                row![
                                    Icon::Check.view(12.5, text_muted),
                                    text(title_str)
                                        .size(12.0)
                                        .font(font_medium())
                                        .color(text_secondary),
                                    Icon::ChevronDown.view(12.5, text_muted),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center),
                            )
                            .on_press(Message::ToggleConfirmationExpand(idx))
                            .padding([4, 10])
                            .style(move |_, status| {
                                let mut st = ghost_btn_style(status, bg_hover, text_secondary, 12.0);
                                if st.background.is_none() {
                                    st.background = Some(Background::Color(bg_thought));
                                }
                                st.border = Border {
                                    radius: 12.0.into(),
                                    width: 1.0,
                                    color: border_subtle,
                                };
                                st
                            });
                            content = content.push(pill);
                        } else {
                        let approve_lbl = if conf.approve_text.trim().is_empty() {
                            t(loc, "Allow").to_string()
                        } else {
                            conf.approve_text.clone()
                        };
                        let deny_lbl = if conf.deny_text.trim().is_empty() {
                            t(loc, "Deny").to_string()
                        } else {
                            conf.deny_text.clone()
                        };
                        let mut hdr_row = row![
                            text(title_str)
                                .size(14.0)
                                .font(font_semibold())
                                .color(text_primary),
                            space::horizontal(),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .width(Fill);
                        if !interactive {
                            hdr_row = hdr_row.push(
                                button(Icon::ChevronUp.view(13.0, text_muted))
                                    .on_press(Message::ToggleConfirmationExpand(idx))
                                    .padding([2, 6])
                                    .style(move |_, status| {
                                        ghost_btn_style(status, bg_hover, text_secondary, 6.0)
                                    }),
                            );
                        }
                        let mut card_col = column![hdr_row].spacing(8);
                        if !conf.description.trim().is_empty() {
                            card_col = card_col.push(
                                text(&conf.description)
                                    .size(13.5)
                                    .line_height(text::LineHeight::Relative(1.45))
                                    .color(text_primary)
                                    .wrapping(text::Wrapping::WordOrGlyph),
                            );
                        }
                        if !conf.command.trim().is_empty() {
                            let details_label = match loc {
                                crate::i18n::Locale::Ru => "Подробности",
                                crate::i18n::Locale::Ko => crate::i18n::t(crate::i18n::Locale::Ko, "Details"),
                                crate::i18n::Locale::Ja => "詳細",
                                crate::i18n::Locale::Zh => "详情",
                                crate::i18n::Locale::En => "Details",
                            };
                            let cmd_is_long = conf.command.chars().count() > 600;
                            let cmd_expanded = self.expanded_confirmation_msgs.contains(&idx);
                            let cmd_display = if cmd_is_long && !cmd_expanded {
                                let truncated: String = conf.command.chars().take(600).collect();
                                format!("{truncated}…")
                            } else {
                                conf.command.clone()
                            };
                            let mut details_hdr = row![
                                text(format!(">_ {details_label}"))
                                    .size(12.0)
                                    .font(font_medium())
                                    .color(text_secondary),
                                space::horizontal(),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center)
                            .width(Fill);
                            if cmd_is_long {
                                let toggle_lbl = if cmd_expanded {
                                    match loc {
                                        crate::i18n::Locale::Ru => "Свернуть",
                                        crate::i18n::Locale::Ja => "折りたたむ",
                                        crate::i18n::Locale::Zh => "收起",
                                        _ => "Collapse",
                                    }
                                } else {
                                    match loc {
                                        crate::i18n::Locale::Ru => "Показать полностью",
                                        crate::i18n::Locale::Ja => "すべて表示",
                                        crate::i18n::Locale::Zh => "展开全部",
                                        _ => "Show all",
                                    }
                                };
                                details_hdr = details_hdr.push(
                                    button(text(toggle_lbl).size(11.5).color(accent))
                                        .on_press(Message::ToggleConfirmationExpand(idx))
                                        .padding([2, 6])
                                        .style(move |_, status| {
                                            ghost_btn_style(status, bg_hover, accent, 6.0)
                                        }),
                                );
                            }
                            details_hdr = details_hdr.push(
                                tooltip(
                                    button(Icon::Copy.view(12.5, text_secondary))
                                        .on_press(Message::CopyConfirmationCommand(idx))
                                        .padding([2, 5])
                                        .style(move |_, status| {
                                            ghost_btn_style(status, bg_hover, text_primary, 6.0)
                                        }),
                                    container(
                                        text(t(loc, "Copy command"))
                                            .size(11.5)
                                            .color(text_primary),
                                    )
                                    .padding([4, 8])
                                    .style(move |_| container::Style {
                                        background: Some(Background::Color(bg_composer)),
                                        border: Border {
                                            radius: 7.0.into(),
                                            width: 1.0,
                                            color: border_subtle,
                                        },
                                        ..container::Style::default()
                                    }),
                                    tooltip::Position::Top,
                                ),
                            );
                            let cmd_body: Element<'_, Message> = if cmd_expanded {
                                container(
                                    scrollable(
                                        text(cmd_display)
                                            .size(12.0)
                                            .font(iced::Font::MONOSPACE)
                                            .color(text_secondary)
                                            .wrapping(text::Wrapping::WordOrGlyph),
                                    )
                                    .direction(scrollable::Direction::Vertical(
                                        scrollable::Scrollbar::new().width(5).scroller_width(5),
                                    ))
                                    .style(move |_, status| {
                                        AppTheme::subtle_scrollable_style_with_fg(
                                            text_primary,
                                            status,
                                        )
                                    })
                                    .width(Fill),
                                )
                                .max_height(260.0)
                                .width(Fill)
                                .into()
                            } else {
                                text(cmd_display)
                                    .size(12.0)
                                    .font(iced::Font::MONOSPACE)
                                    .color(text_secondary)
                                    .wrapping(text::Wrapping::WordOrGlyph)
                                    .into()
                            };
                            let details_col = column![details_hdr, cmd_body].spacing(6);
                            card_col = card_col.push(
                                container(details_col)
                                    .padding([10, 12])
                                    .width(Fill)
                                    .style(move |_| container::Style {
                                        background: Some(Background::Color(self.palette.bg_canvas)),
                                        border: Border {
                                            radius: 10.0.into(),
                                            width: 1.0,
                                            color: border_subtle,
                                        },
                                        ..container::Style::default()
                                    }),
                            );
                        }
                        let deny_btn = button(
                            text(deny_lbl)
                                .size(12.5)
                                .font(font_medium())
                                .color(if interactive {
                                    text_secondary
                                } else {
                                    text_muted
                                }),
                        )
                        .on_press_maybe(interactive.then_some(Message::RespondToolConfirmation(false)))
                        .padding([7, 16])
                        .style(move |_, status| {
                            if !interactive {
                                button::Style {
                                    background: Some(Background::Color(bg_hover)),
                                    text_color: text_muted,
                                    border: Border {
                                        radius: 16.0.into(),
                                        width: 1.0,
                                        color: border_subtle,
                                    },
                                    ..button::Style::default()
                                }
                            } else {
                                ghost_btn_style(status, bg_hover, text_primary, 16.0)
                            }
                        });
                        let approve_btn = button(
                            text(approve_lbl)
                                .size(12.5)
                                .font(font_medium())
                                .color(if interactive { accent } else { text_muted }),
                        )
                        .on_press_maybe(interactive.then_some(Message::RespondToolConfirmation(true)))
                        .padding([7, 16])
                        .style(move |_, status| {
                            if !interactive {
                                button::Style {
                                    background: Some(Background::Color(bg_hover)),
                                    text_color: text_muted,
                                    border: Border {
                                        radius: 16.0.into(),
                                        width: 1.0,
                                        color: border_subtle,
                                    },
                                    ..button::Style::default()
                                }
                            } else {
                                let hovered = matches!(status, button::Status::Hovered);
                                button::Style {
                                    background: Some(Background::Color(if hovered {
                                        bg_hover
                                    } else {
                                        accent_soft
                                    })),
                                    text_color: accent,
                                    border: Border {
                                        radius: 16.0.into(),
                                        width: 1.0,
                                        color: accent,
                                    },
                                    ..button::Style::default()
                                }
                            }
                        });
                        card_col = card_col.push(
                            row![space::horizontal(), deny_btn, approve_btn]
                                .spacing(8)
                                .align_y(Alignment::Center)
                                .width(Fill),
                        );
                        content = content.push(
                            container(card_col)
                                .padding([14, 16])
                                .max_width(580.0)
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
                    }

                    if let Some(fu) = &msg.follow_up {
                        content = content.push(
                            container(
                                text(&fu.label)
                                    .size(15.0)
                                    .line_height(text::LineHeight::Relative(1.62))
                                    .color(text_primary)
                                    .wrapping(text::Wrapping::WordOrGlyph),
                            )
                            .padding(Padding {
                                top: 6.0,
                                right: 0.0,
                                bottom: 0.0,
                                left: 0.0,
                            }),
                        );
                        if !is_streaming_here {
                            let yes_btn = button(
                                row![
                                    Icon::CornerDownRight.view(14.0, text_secondary),
                                    text(t(loc, "Yes"))
                                        .size(13.5)
                                        .font(font_medium())
                                        .color(text_primary),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center),
                            )
                            .on_press(Message::SendFollowUp(idx))
                            .padding([8, 16])
                            .style(move |_, status| {
                                let hovered = matches!(status, button::Status::Hovered);
                                button::Style {
                                    background: Some(Background::Color(if hovered {
                                        bg_hover
                                    } else {
                                        bg_chip
                                    })),
                                    text_color: text_primary,
                                    border: Border {
                                        radius: 18.0.into(),
                                        ..Border::default()
                                    },
                                    ..button::Style::default()
                                }
                            });
                            content = content.push(
                                row![space::horizontal(), yes_btn]
                                    .width(Fill)
                                    .align_y(Alignment::Center),
                            );
                        }
                    }

                    // Follow-up suggestion card group (<ElicitationsGroup>) placed directly below the body/FollowUp.
                    if !is_streaming_here
                        && let Some(group) = &msg.elicitations
                        && !group.items.is_empty()
                    {
                        let mut el_col = column![].spacing(12).width(Fill);
                        if !group.message.is_empty() {
                            el_col = el_col.push(
                                text(&group.message)
                                    .size(15.0)
                                    .line_height(text::LineHeight::Relative(1.5))
                                    .color(text_primary)
                                    .wrapping(text::Wrapping::WordOrGlyph),
                            );
                        }
                        for (chunk_idx, chunk) in group.items.chunks(3).enumerate() {
                            let base_idx = chunk_idx * 3;
                            let mut card_row = row![].spacing(12).width(Fill);
                            for (offset, item) in chunk.iter().enumerate() {
                                let item_idx = base_idx + offset;
                                let card_btn = button(
                                    column![
                                        text(&item.label)
                                            .size(13.5)
                                            .line_height(text::LineHeight::Relative(1.45))
                                            .font(font_medium())
                                            .color(text_primary)
                                            .wrapping(text::Wrapping::WordOrGlyph),
                                        space::vertical(),
                                        Icon::CornerDownRight.view(14.5, text_secondary),
                                    ]
                                    .width(Fill)
                                    .height(Fill),
                                )
                                .on_press(Message::SendElicitation(idx, item_idx))
                                .padding([14, 15])
                                .width(Length::FillPortion(1))
                                .height(Length::Fixed(104.0))
                                .style(move |_, status| {
                                    let hovered = matches!(status, button::Status::Hovered);
                                    button::Style {
                                        background: Some(Background::Color(if hovered {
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
                                });
                                card_row = card_row.push(card_btn);
                            }
                            if chunk.len() < 3 {
                                for _ in chunk.len()..3 {
                                    card_row = card_row.push(
                                        space::horizontal().width(Length::FillPortion(1)),
                                    );
                                }
                            }
                            el_col = el_col.push(card_row);
                        }
                        content = content.push(
                            container(el_col).padding(Padding {
                                top: 12.0,
                                right: 0.0,
                                bottom: 0.0,
                                left: 0.0,
                            }),
                        );
                    }
                }
        (content, has_body)
    }
}
