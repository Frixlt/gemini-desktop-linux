#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(crate) fn view_composer(&self, is_welcome: bool) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let bg_active = pal.bg_active;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let success = pal.success;

        let sidebar_used_w = if self.sidebar_open {
            self.sidebar_width
        } else {
            0.0
        };
        let inspector_used_w = if self.inspector.open {
            self.inspector_width + 6.0
        } else {
            0.0
        };
        let chat_pane_w = (self.window_width - sidebar_used_w - inspector_used_w).max(280.0);
        let min_h = if is_welcome { 52.0 } else { 42.0 };
        let max_h = (self.window_height * 0.36).clamp(160.0, 320.0);
        let line_h = 21.0;
        let max_visual_lines = ((max_h / line_h).ceil() as usize).max(2);
        let card_w = (chat_pane_w - 48.0).min(CONTENT_MAX_WIDTH);
        let editor_inner_w = (card_w - 46.0).max(160.0);
        let visual_lines =
            estimate_composer_visual_lines(&self.composer, editor_inner_w, max_visual_lines);
        let editor_height = (visual_lines as f32 * line_h + 14.0).clamp(min_h, max_h);

        let placeholder: String = if self.composer_mode == ComposerMode::Task {
            t(loc, "Describe a task").to_string()
        } else if !is_welcome {
            t(loc, "Type @ to see connectors, skills, and more").to_string()
        } else {
            t(loc, "Ask Gemini").to_string()
        };

        let editor = text_editor(&self.composer)
            .placeholder(placeholder)
            .on_action(Message::EditorAction)
            .key_binding(|key_press| {
                if matches!(
                    key_press.key.as_ref(),
                    keyboard::Key::Named(keyboard::key::Named::Enter)
                ) && !key_press.modifiers.shift()
                {
                    Some(text_editor::Binding::Custom(Message::SendPrompt))
                } else if matches!(key_press.status, text_editor::Status::Focused { .. })
                    && key_press.modifiers.command()
                    && !key_press.modifiers.alt()
                    && !key_press.modifiers.shift()
                    && key_press.key.to_latin(key_press.physical_key) == Some('v')
                {
                    Some(text_editor::Binding::Custom(Message::PasteFromClipboard {
                        fallback_to_editor: true,
                    }))
                } else if matches!(key_press.status, text_editor::Status::Focused { .. })
                    && key_press.modifiers.command()
                    && !key_press.modifiers.alt()
                    && key_press.modifiers.shift()
                    && key_press.key.to_latin(key_press.physical_key) == Some('v')
                {
                    Some(text_editor::Binding::Custom(
                        Message::PastePlainTextFromClipboard,
                    ))
                } else {
                    text_editor::Binding::from_key_press(key_press)
                }
            })
            .size(14.5)
            .padding(Padding {
                top: 4.0,
                right: 6.0,
                bottom: 2.0,
                left: 6.0,
            })
            .height(Length::Fixed(editor_height))
            .style(move |_, _| text_editor::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: Border::default(),
                placeholder: text_muted,
                value: text_primary,
                selection: bg_active,
            });

        let mut card_col = column![].spacing(6).width(Fill);

        card_col = self.push_composer_attachments_and_quote(card_col);

        card_col = card_col.push(editor);

        // Bottom-left: + tools/attachments popover toggle + [Share screen] pill button.
        let plus_icon = if self.tools_menu_open {
            Icon::Close.view(17.5, text_primary)
        } else {
            Icon::Plus.view(19.0, text_primary)
        };
        let attach_btn = button(container(plus_icon).center(Fill))
            .on_press(Message::ToggleToolsMenu)
            .padding(0)
            .width(Length::Fixed(34.0))
            .height(Length::Fixed(34.0))
            .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 17.0));

        let screen_menu_open = self.screenshot_menu_open;
        // Priority-ordered responsive compression so Send/Mic never overflows off-screen:
        // 1) Share screen -> icon only (+ tooltip)
        // 2) Cancel button -> stop square only (+ tooltip)
        // 3) Target PC selector -> status dot + laptop icon only (+ tooltip)
        let has_extra_chips = feature_mode_label(self.selected_feature_mode).is_some()
            || self.composer_mode == ComposerMode::Task
            || self.active_conv_is_monothread;
        let compact_screen = chat_pane_w < if has_extra_chips { 820.0 } else { 700.0 };
        let compact_cancel = chat_pane_w < 620.0;
        let compact_device = chat_pane_w < if feature_mode_label(self.selected_feature_mode).is_some() { 700.0 } else { 540.0 };

        let screen_btn_content: Element<'_, Message> = if self.screen_capturing {
            if compact_screen {
                crate::loading::inline_button(pal, self.loading_phase, "", 13.0, text_primary)
            } else {
                crate::loading::inline_button(
                    pal,
                    self.loading_phase,
                    t(loc, "Capturing..."),
                    13.0,
                    text_primary,
                )
            }
        } else if compact_screen {
            Icon::ScreenShare.view(16.0, text_primary).into()
        } else {
            row![
                Icon::ScreenShare.view(16.0, text_primary),
                text(t(loc, "Share screen"))
                    .size(13)
                    .font(font_medium())
                    .color(text_primary),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
        };
        let screen_btn_raw = button(screen_btn_content)
            .on_press(Message::ToggleScreenshotMenu)
            .padding(if compact_screen { [6, 9] } else { [6, 13] })
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(if screen_menu_open || hovered {
                        bg_hover
                    } else {
                        bg_chip
                    })),
                    text_color: text_primary,
                    border: Border {
                        radius: 16.0.into(),
                        width: 1.0,
                        color: if screen_menu_open {
                            accent
                        } else {
                            border_subtle
                        },
                    },
                    ..button::Style::default()
                }
            });
        let screen_btn: Element<'_, Message> = if compact_screen {
            tooltip(
                screen_btn_raw,
                container(text(t(loc, "Share screen")).size(11.5).color(text_primary))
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
            )
            .into()
        } else {
            screen_btn_raw.into()
        };

        let (model_btn, right_actions) = self.view_composer_right_actions(is_welcome, compact_cancel);

        let mut left_controls = row![attach_btn, screen_btn]
            .spacing(6)
            .align_y(Alignment::Center);

        if let Some(f_label) = feature_mode_label(self.selected_feature_mode) {
            let f_text = if compact_device {
                truncate_single_line(t(loc, f_label), 12)
            } else if compact_screen {
                truncate_single_line(t(loc, f_label), 18)
            } else {
                truncate_single_line(t(loc, f_label), 24)
            };
            let feature_chip = container(
                row![
                    Icon::Sparkle.view(13.0, accent),
                    text(f_text)
                        .size(12.5)
                        .font(font_medium())
                        .color(accent),
                    button(container(Icon::Close.view(11.0, accent)).center(Fill))
                        .on_press(Message::ClearFeatureMode)
                        .padding(0)
                        .width(Length::Fixed(18.0))
                        .height(Length::Fixed(18.0))
                        .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 9.0)),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding([4, 9])
            .style(move |_| container::Style {
                background: Some(Background::Color(accent_soft)),
                border: Border {
                    radius: 14.0.into(),
                    width: 1.0,
                    color: accent,
                },
                ..container::Style::default()
            });
            left_controls = left_controls.push(feature_chip);
        }

        if self.computer_use.attached {
            left_controls = left_controls.push(self.view_computer_use_chip());
        }

        // Show the target device chip in Task mode or the Agent (Monothread) tab to inspect or switch the linked PC.
        if self.composer_mode == ComposerMode::Task || self.active_conv_is_monothread {
            let selected_dev = self.selected_target_device();
            let dev_max_chars = if compact_screen { 11 } else { 16 };
            let (dev_label, dev_online) = if let Some(dev) = selected_dev {
                let is_local = !self.remote_status.device_id.is_empty()
                    && dev
                        .device_id
                        .eq_ignore_ascii_case(&self.remote_status.device_id);
                let online = if is_local {
                    self.remote_status.remote_enabled && self.remote_status.punctual_connected
                } else {
                    dev.remote_enabled
                };
                (truncate_single_line(&dev.device_name, dev_max_chars), online)
            } else {
                (truncate_single_line(t(loc, "Select remote PC"), dev_max_chars), false)
            };
            let dot_color = if dev_online { success } else { text_muted };
            let dev_dot = container(space::horizontal())
                .width(Length::Fixed(7.0))
                .height(Length::Fixed(7.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(dot_color)),
                    border: Border {
                        radius: 4.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                });
            let dev_chevron = if self.device_menu_open {
                Icon::ChevronUp.view(13.5, text_primary)
            } else {
                Icon::ChevronDown.view(13.5, text_primary)
            };
            let dev_open = self.device_menu_open;
            let dev_tip_label = dev_label.clone();
            let dev_btn_inner: Element<'_, Message> = if compact_device {
                row![dev_dot, Icon::Laptop.view(14.5, text_primary)]
                    .spacing(5)
                    .align_y(Alignment::Center)
                    .into()
            } else {
                row![
                    dev_dot,
                    Icon::Laptop.view(14.5, text_primary),
                    text(dev_label)
                        .size(12.5)
                        .font(font_medium())
                        .color(text_primary)
                        .wrapping(text::Wrapping::None),
                    dev_chevron,
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .into()
            };
            let device_btn_raw = button(container(dev_btn_inner).center_y(Fill))
                .on_press(Message::ToggleDeviceMenu)
                .height(Length::Fixed(34.0))
                .padding(if compact_device { [0, 9] } else { [0, 11] })
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if dev_open || hovered {
                            bg_hover
                        } else {
                            bg_chip
                        })),
                        text_color: text_primary,
                        border: Border {
                            radius: 16.0.into(),
                            width: 1.0,
                            color: if dev_open { accent } else { border_subtle },
                        },
                        ..button::Style::default()
                    }
                });
            let device_btn: Element<'_, Message> = if compact_device {
                tooltip(
                    device_btn_raw,
                    container(text(dev_tip_label).size(11.5).color(text_primary))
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
                )
                .into()
            } else {
                device_btn_raw.into()
            };
            left_controls = left_controls.push(device_btn);
        }

        let right_cluster = row![model_btn, right_actions]
            .spacing(6)
            .align_y(Alignment::Center);
        let toolbar: Element<'_, Message> = if chat_pane_w < 500.0 {
            column![
                left_controls.wrap().vertical_spacing(6),
                row![space::horizontal(), right_cluster]
                    .align_y(Alignment::Center)
                    .width(Fill),
            ]
            .spacing(8)
            .width(Fill)
            .into()
        } else {
            row![
                container(left_controls.wrap().vertical_spacing(6))
                    .center_y(Length::Shrink)
                    .width(Fill),
                right_cluster,
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Fill)
            .into()
        };

        card_col = card_col.push(toolbar);

        let shadow_alpha = if pal.is_dark { 0.34 } else { 0.065 };
        container(card_col)
            .padding(Padding {
                top: 15.0,
                right: 16.0,
                bottom: 12.0,
                left: 18.0,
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
                    offset: Vector::new(0.0, 4.0),
                    blur_radius: 20.0,
                },
                ..container::Style::default()
            })
            .into()
    }

}
