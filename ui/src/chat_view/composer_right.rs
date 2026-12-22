#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_composer_right_actions(
        &self,
        _is_welcome: bool,
        compact_cancel: bool,
    ) -> (Element<'_, Message>, Element<'_, Message>) {
        let loc = self.locale;
        let pal = &self.palette;
        let is_dark = pal.is_dark;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let accent = pal.accent;
        let danger = pal.danger;

        // Bottom-right: model/effort selector + mic / send (beside mic when typing) / stop (while streaming).
        let selected_model = self.selected_model();
        let model_label = selected_model
            .map(|m| m.pill_label().to_string())
            .unwrap_or_else(|| t(loc, "Auto").into());
        let effort_label = selected_model
            .filter(|m| m.supports_thinking)
            .map(|_| match self.thinking_level {
                THINKING_LOW => t(loc, "Low"),
                THINKING_HIGH => t(loc, "High"),
                _ => t(loc, "Medium"),
            });
        let chevron = if self.model_menu_open {
            Icon::ChevronUp.view(14.5, text_primary)
        } else {
            Icon::ChevronDown.view(14.5, text_primary)
        };
        let menu_open = self.model_menu_open;
        let mut model_row = row![
            text(model_label)
                .size(13)
                .font(font_medium())
                .color(text_primary),
        ]
        .spacing(5)
        .align_y(Alignment::Center);
        if let Some(effort) = effort_label {
            model_row = model_row.push(
                text(effort)
                    .size(13)
                    .font(font_regular())
                    .color(text_secondary),
            );
        }
        model_row = model_row.push(chevron);
        let model_btn = button(model_row)
            .on_press(Message::ToggleModelMenu)
            .padding([6, 10])
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if menu_open || hovered {
                        bg_hover
                    } else {
                        Color::TRANSPARENT
                    })),
                    text_color: text_primary,
                    border: Border {
                        radius: 16.0.into(),
                        ..Border::default()
                    },
                    ..button::Style::default()
                }
            });

        let can_send = self.composer_has_text || !self.attached_files.is_empty();
        let is_recording = self.voice_recorder.is_some();

        let stop_bg = mix(bg_composer, text_primary, if is_dark { 0.12 } else { 0.08 });
        let stop_bg_hover = mix(bg_composer, text_primary, if is_dark { 0.20 } else { 0.14 });
        let send_bg = mix(bg_composer, accent, if is_dark { 0.28 } else { 0.20 });
        let send_bg_hover = mix(bg_composer, accent, if is_dark { 0.38 } else { 0.30 });

        let mut right_actions = row![].spacing(6).align_y(Alignment::Center);
        let can_abort = self.is_streaming || self.has_bg_stream_for_active_conv();
        if can_abort {
            let cancel_label = match loc {
                crate::i18n::Locale::Ru => "Отменить",
                _ => t(loc, "Cancel"),
            };
            let stop_inner: Element<'_, Message> = if compact_cancel {
                container(Icon::Stop.view(13.0, text_strong))
                    .center(Fill)
                    .into()
            } else {
                row![
                    Icon::Stop.view(13.0, text_strong),
                    text(cancel_label)
                        .size(12.0)
                        .font(font_medium())
                        .color(text_strong),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .into()
            };
            let mut stop_btn_raw = button(stop_inner)
                .on_press(Message::AbortStream)
                .height(Length::Fixed(34.0))
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if hovered {
                            stop_bg_hover
                        } else {
                            stop_bg
                        })),
                        text_color: text_strong,
                        border: Border {
                            radius: 17.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                });
            stop_btn_raw = if compact_cancel {
                stop_btn_raw.width(Length::Fixed(34.0)).padding(0)
            } else {
                stop_btn_raw.padding([6, 12])
            };
            let stop_tip = if compact_cancel {
                format!("{cancel_label} (Esc)")
            } else {
                "Esc".to_string()
            };
            let stop_btn = tooltip(
                stop_btn_raw,
                container(text(stop_tip).size(11.0).color(text_secondary))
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
            );
            if can_send {
                let queue_btn_raw =
                    button(container(Icon::ArrowUp.view(16.5, text_strong)).center(Fill))
                        .on_press(Message::QueuePrompt)
                        .padding(0)
                        .width(Length::Fixed(34.0))
                        .height(Length::Fixed(34.0))
                        .style(move |_, status| {
                            let hovered = matches!(status, button::Status::Hovered);
                            button::Style {
                                background: Some(Background::Color(if hovered {
                                    send_bg_hover
                                } else {
                                    send_bg
                                })),
                                text_color: text_strong,
                                border: Border {
                                    radius: 17.0.into(),
                                    ..Border::default()
                                },
                                ..button::Style::default()
                            }
                        });
                let queue_btn = tooltip(
                    queue_btn_raw,
                    container(text(t(loc, "Queue message")).size(11.0).color(text_secondary))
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
                );
                right_actions = right_actions.push(queue_btn);
            }
            right_actions = right_actions.push(stop_btn);
        } else if is_recording {
            let rec_btn = button(
                row![
                    Icon::MicOff.view(13.0, Color::WHITE),
                    text(match loc {
                        crate::i18n::Locale::Ko => crate::i18n::ko_fmt1("seconds", &self.recording_seconds.to_string()),
                        crate::i18n::Locale::En => format!("{}s", self.recording_seconds),
                        crate::i18n::Locale::Ru => format!("{} с", self.recording_seconds),
                        crate::i18n::Locale::Ja | crate::i18n::Locale::Zh => {
                            format!("{}秒", self.recording_seconds)
                        }
                    })
                    .size(12)
                    .font(font_medium())
                    .color(Color::WHITE),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press(Message::ToggleVoiceRecording)
            .padding([6, 11])
            .style(move |_, _| button::Style {
                background: Some(Background::Color(danger)),
                text_color: Color::WHITE,
                border: Border {
                    radius: 16.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            });
            right_actions = right_actions.push(rec_btn);
        } else {
            // Keep the mic button visible while typing, placing a soft pastel send button to its right when sendable.
            let mic_btn = button(container(Icon::Mic.view(18.5, text_primary)).center(Fill))
                .on_press(Message::ToggleVoiceRecording)
                .padding(0)
                .width(Length::Fixed(34.0))
                .height(Length::Fixed(34.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 17.0));
            right_actions = right_actions.push(mic_btn);

            if can_send {
                let send_fill = if self.queued.send_btn_hovered {
                    send_bg_hover
                } else {
                    send_bg
                };
                let send_visual = container(Icon::ArrowUp.view(16.5, text_strong))
                    .center(Length::Fixed(34.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(send_fill)),
                        text_color: Some(text_strong),
                        border: Border {
                            radius: 17.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    });
                let send_area = iced::widget::mouse_area(
                    container(send_visual)
                        .id("composer-send")
                        .width(Length::Fixed(34.0))
                        .height(Length::Fixed(34.0)),
                )
                .interaction(iced::mouse::Interaction::Pointer)
                .on_enter(Message::SendBtnHovered(true))
                .on_exit(Message::SendBtnHovered(false))
                .on_press(Message::SendBtnPressed)
                .on_release(Message::SendBtnReleased);
                let send_tip = tooltip(
                    send_area,
                    container(text(t(loc, "Hold to queue")).size(11.0).color(text_secondary))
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
                );
                right_actions = right_actions.push(
                    container(send_tip)
                        .width(Length::Fixed(34.0))
                        .height(Length::Fixed(34.0)),
                );
            } else {
                // Speak to Window / Live screen + voice quick button (matches macOS Gemini Desktop).
                let speak_btn_raw = button(
                    container(Icon::ScreenShare.view(16.5, Color::WHITE)).center(Fill),
                )
                .on_press(Message::StartSpeakToWindow)
                .padding(0)
                .width(Length::Fixed(34.0))
                .height(Length::Fixed(34.0))
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    let base = if is_dark {
                        Color::from_rgb(0.18, 0.36, 0.78)
                    } else {
                        accent
                    };
                    let hover_bg = if is_dark {
                        Color::from_rgb(0.24, 0.44, 0.88)
                    } else {
                        Color::from_rgb(
                            (accent.r * 0.9).clamp(0.0, 1.0),
                            (accent.g * 0.9).clamp(0.0, 1.0),
                            (accent.b * 0.9).clamp(0.0, 1.0),
                        )
                    };
                    button::Style {
                        background: Some(Background::Color(if hovered { hover_bg } else { base })),
                        text_color: Color::WHITE,
                        border: Border {
                            radius: 17.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                });
                let speak_btn = tooltip(
                    speak_btn_raw,
                    container(
                        column![
                            text(t(loc, "Speak to Window"))
                                .size(11.5)
                                .font(font_medium())
                                .color(text_strong),
                            text(t(loc, "Voice + screen live mode"))
                                .size(10.5)
                                .color(text_secondary),
                        ]
                        .spacing(2),
                    )
                    .padding([5, 9])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
                    tooltip::Position::Top,
                );
                right_actions = right_actions.push(speak_btn);
            }
        }
        (model_btn.into(), right_actions.into())
    }
}
