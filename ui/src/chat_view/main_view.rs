#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(crate) fn view_main(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let warning = pal.warning;
        let danger = pal.danger;

        let top_bar = self.view_main_top_bar();


        let is_welcome_view = self.active_section == ActiveSection::Chat
            && !self.loading_history
            && self.messages.is_empty();

        // Assemble body area:
        // Keep the top progress line, drag banner, error banner, and temporary chat banner in a single fixed slot (top_banners, child 1)
        // so refreshing (refreshing_conversation) or toggling banners doesn't shift the iced widget tree index of main_content (child 2)
        // and reset the CHAT_SCROLL_ID scroll offset back to the top (0).
        let mut top_banners = column![].width(Fill);
        if self.is_main_content_loading() {
            top_banners = top_banners.push(crate::loading::top_bar(pal, self.loading_phase));
        }

        if self.active_section == ActiveSection::Chat
            && self.active_conv_is_monothread
            && self.agent_runs_open
            && !self.agent_runs.is_empty()
        {
            let mut runs_col = column![].spacing(6).width(Fill);
            for run in self.agent_runs.iter().take(6) {
                let state_badge = match run.state_label.as_str() {
                    "running" | "queued" => t(loc, "In progress"),
                    "needs_input" => t(loc, "Needs attention"),
                    "completed" => t(loc, "Done"),
                    "stopped" => t(loc, "Stop"),
                    "failed" => t(loc, "Failed"),
                    other => other,
                };
                let subtitle = if !run.activity_text.is_empty() {
                    run.activity_text.as_str()
                } else {
                    run.summary.as_str()
                };
                let mut r = row![
                    text(format!("[{state_badge}]"))
                        .size(11.5)
                        .font(font_medium())
                        .color(if run.state_label == "needs_input" {
                            warning
                        } else if run.state_label == "running" {
                            accent
                        } else {
                            text_muted
                        }),
                    text(truncate_single_line(&run.title, 44))
                        .size(12.5)
                        .font(font_medium())
                        .color(text_primary),
                ]
                .spacing(8)
                .align_y(Alignment::Center);
                if !subtitle.is_empty() {
                    r = r.push(
                        text(truncate_single_line(subtitle, 50))
                            .size(11.5)
                            .color(text_secondary),
                    );
                }
                r = r.push(space::horizontal());
                if matches!(run.state_label.as_str(), "running" | "queued" | "needs_input") {
                    r = r.push(
                        button(text(t(loc, "Stop")).size(11.5).color(danger))
                            .on_press(Message::ApplyAgentTaskAction {
                                task_id: run.task_id.clone(),
                                run_id: run.run_id.clone(),
                                revision: run.revision,
                                action: "stop_run".into(),
                            })
                            .padding([3, 8])
                            .style(move |_, status| ghost_btn_style(status, bg_hover, danger, 8.0)),
                    );
                } else if run.can_retry {
                    r = r.push(
                        button(text(t(loc, "Retry")).size(11.5).color(accent))
                            .on_press(Message::ApplyAgentTaskAction {
                                task_id: run.task_id.clone(),
                                run_id: run.run_id.clone(),
                                revision: run.revision,
                                action: "retry_run".into(),
                            })
                            .padding([3, 8])
                            .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 8.0)),
                    );
                }
                runs_col = runs_col.push(r);
            }
            top_banners = top_banners.push(
                container(runs_col)
                    .padding([10, 18])
                    .width(Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            width: 1.0,
                            color: border_subtle,
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }),
            );
        }

        if self.file_hovering {
            top_banners = top_banners.push(
                container(
                    row![
                        Icon::AttachFile.view(15.0, accent),
                        text(t(loc, "Drop files here to attach to your prompt (images, PDFs, docs, code)"))
                            .size(13)
                            .font(font_medium())
                            .color(accent),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding([9, 18])
                .width(Fill)
                .center_x(Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(accent_soft)),
                    border: Border {
                        width: 1.0,
                        color: accent,
                        ..Border::default()
                    },
                    ..container::Style::default()
                }),
            );
        }

        if let Some(bar) = self.view_computer_use_bar() {
            top_banners = top_banners.push(bar);
        }

        if let Some(err) = &self.error_banner {
            let err_bg = Color::from_rgba(danger.r, danger.g, danger.b, 0.12);
            let display_err = format_error_banner_text(err);
            top_banners = top_banners.push(
                container(
                    row![
                        text(display_err)
                            .size(12.5)
                            .color(danger)
                            .width(Fill)
                            .wrapping(text::Wrapping::WordOrGlyph),
                        button(text(t(loc, "Close")).size(12))
                            .on_press(Message::DismissError)
                            .padding([4, 10])
                            .style(move |_, status| ghost_btn_style(status, bg_hover, danger, 8.0)),
                    ]
                    .align_y(Alignment::Center)
                    .spacing(12)
                    .width(Fill),
                )
                .padding([8, 18])
                .width(Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(err_bg)),
                    ..container::Style::default()
                }),
            );
        }

        if self.temporary_chat && !self.messages.is_empty() {
            let warn_bg = Color::from_rgba(warning.r, warning.g, warning.b, 0.10);
            top_banners = top_banners.push(
                container(
                    text(t(
                        loc,
                        "Temporary chat · This chat won't appear in recent history or be saved.",
                    ))
                        .size(12)
                        .color(text_secondary),
                )
                .padding([6, 18])
                .width(Fill)
                .center_x(Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(warn_bg)),
                    ..container::Style::default()
                }),
            );
        }

        let main_content: Element<'_, Message> = match &self.active_section {
            ActiveSection::Library => self.view_library(),
            ActiveSection::Images => self.view_images(),
            ActiveSection::Schedules => self.view_schedules(),
            ActiveSection::Student => self.view_student(),
            ActiveSection::Notebooks => self.view_notebooks(),
            ActiveSection::GemsHub => self.view_gems_hub(),
            ActiveSection::Videos => self.view_videos(),
            ActiveSection::Personalize => self.view_personalize(),
            ActiveSection::UsageLimits => self.view_usage_limits(),
            ActiveSection::Gem(bot_id) => self.view_gem_landing(bot_id),
            ActiveSection::Chat => {
                if self.loading_history {
                    let loading_area = crate::loading::centered_spinner(
                        pal,
                        self.loading_phase,
                        t(loc, "Loading conversation history..."),
                    );
                    column![loading_area, self.view_chat_composer_dock()]
                        .width(Fill)
                        .height(Fill)
                        .into()
                } else if self.messages.is_empty() {
                    self.view_welcome()
                } else {
                    self.view_chat_messages()
                }
            }
        };

        let body = column![top_bar, top_banners, main_content]
            .width(Fill)
            .height(Fill);

        // Apply a soft radial glow on the welcome screen and Image Studio.
        // Always keep body's tree position (Stack child 1) and popover stack (child 0 = layered) fixed
        // so opening/closing popovers or switching views doesn't reset inner Scrollable offsets.
        let show_glow = is_welcome_view || self.active_section == ActiveSection::Images;
        let bg_layer: Element<'_, Message> = if show_glow {
            let glow_color = if is_welcome_view && self.composer_mode == ComposerMode::Task {
                pal.glow_task_color
            } else {
                pal.glow_color
            };
            canvas(WelcomeGlow {
                cache: &self.welcome_glow_cache,
                bg: pal.bg_canvas,
                color: glow_color,
                is_dark: pal.is_dark,
            })
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            space::horizontal()
                .width(Length::Fixed(0.0))
                .height(Length::Fixed(0.0))
                .into()
        };
        let layered: Element<'_, Message> = stack![bg_layer, body].width(Fill).height(Fill).into();

        let mut overlay_stack = stack![layered].width(Fill).height(Fill);
        if let Some((toast_msg, _)) = &self.toast {
            let toast_overlay = container(
                container(text(toast_msg).size(12).color(text_primary))
                    .padding([8, 14])
                    .max_width(300.0)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 14.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        shadow: Shadow {
                            color: Color::from_rgba(0.0, 0.0, 0.0, 0.18),
                            offset: Vector::new(0.0, 2.0),
                            blur_radius: 10.0,
                        },
                        ..container::Style::default()
                    }),
            )
            .padding(Padding {
                top: 0.0,
                right: 16.0,
                bottom: 28.0,
                left: 16.0,
            })
            .width(Fill)
            .height(Fill)
            .align_x(iced::alignment::Horizontal::Left)
            .align_y(iced::alignment::Vertical::Bottom);
            overlay_stack = overlay_stack.push(toast_overlay);
        }
        if self.tools_menu_open {
            overlay_stack = overlay_stack.push(self.view_tools_popover_overlay(is_welcome_view));
        } else if self.screenshot_menu_open {
            overlay_stack =
                overlay_stack.push(self.view_screenshot_popover_overlay(is_welcome_view));
        } else if self.model_menu_open {
            overlay_stack = overlay_stack.push(self.view_model_popover_overlay(is_welcome_view));
        } else if self.device_menu_open {
            overlay_stack = overlay_stack.push(self.view_device_popover_overlay(is_welcome_view));
        } else if self.mention_query.is_some() {
            overlay_stack = overlay_stack.push(self.view_mention_popover_overlay(is_welcome_view));
        }
        overlay_stack.into()
    }

}
