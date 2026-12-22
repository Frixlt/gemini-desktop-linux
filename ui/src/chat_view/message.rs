#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_message<'a>(
        &'a self,
        idx: usize,
        msg: &'a ChatMessage,
        is_last: bool,
    ) -> Element<'a, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let bg_thought = pal.bg_thought;
        let border_subtle = pal.border_subtle;
        let text_secondary = pal.text_secondary;

        match msg.role {
            Role::User => {
                self.view_user_message(idx, msg)
            }
            Role::Model => {
                let is_streaming_here = self.is_streaming && is_last;
                let accent = pal.accent;
                let accent_soft = pal.accent_soft;
                let mut content = column![].spacing(10).width(Fill);

                if msg.is_scheduled_run {
                    let sched_text = if msg.scheduled_title.trim().is_empty() {
                        t(loc, "Scheduled run").to_string()
                    } else {
                        format!(
                            "{} · {}",
                            t(loc, "Scheduled run"),
                            msg.scheduled_title.trim()
                        )
                    };
                    let sched_banner = container(
                        row![
                            Icon::Clock.view(13.0, accent),
                            text(sched_text)
                                .size(12)
                                .font(font_medium())
                                .color(accent),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([5, 11])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(accent_soft)),
                        border: Border {
                            radius: 12.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    });
                    content = content.push(sched_banner);
                }

                // Completed standard responses start straight with the body without extra header chrome,
                // showing the top header only when streaming, running on a remote device, or toggling thoughts.
                let show_header = is_streaming_here
                    || !msg.target_device_name.is_empty()
                    || !msg.thoughts.is_empty();
                if show_header {
                    let mut header = row![sparkle_color(17.0)]
                        .spacing(8)
                        .align_y(Alignment::Center);

                    if !msg.target_device_name.is_empty() {
                        header = header.push(
                            container(
                                row![
                                    Icon::Laptop.view(12.0, accent),
                                    text(&msg.target_device_name)
                                        .size(11.5)
                                        .font(font_medium())
                                        .color(accent),
                                ]
                                .spacing(4)
                                .align_y(Alignment::Center),
                            )
                            .padding([2, 8])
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

                    if !msg.thoughts.is_empty() {
                        let is_thinking_live =
                            !msg.thoughts_expanded && is_streaming_here && msg.raw_text.is_empty();
                        let toggle_label = if msg.thoughts_expanded {
                            t(loc, "Hide thinking")
                        } else if is_thinking_live {
                            t(loc, "Thinking...")
                        } else {
                            t(loc, "Show thinking")
                        };
                        let toggle_icon: Element<'_, Message> = if is_thinking_live {
                            crate::loading::spinner(pal, self.loading_phase, 4.0)
                        } else if msg.thoughts_expanded {
                            Icon::ChevronUp.view(14.0, text_secondary).into()
                        } else {
                            Icon::ChevronDown.view(14.0, text_secondary).into()
                        };
                        header = header.push(
                            button(
                                row![
                                    toggle_icon,
                                    text(toggle_label).size(12).color(text_secondary),
                                ]
                                .spacing(4)
                                .align_y(Alignment::Center),
                            )
                            .on_press(Message::ToggleMessageThoughts(idx))
                            .padding([4, 10])
                            .style(move |_, status| {
                                let hovered = matches!(status, button::Status::Hovered);
                                button::Style {
                                    background: Some(Background::Color(if hovered {
                                        bg_hover
                                    } else {
                                        bg_thought
                                    })),
                                    text_color: text_secondary,
                                    border: Border {
                                        radius: 12.0.into(),
                                        width: 1.0,
                                        color: border_subtle,
                                    },
                                    ..button::Style::default()
                                }
                            }),
                        );
                    }
                    content = content.push(header);
                }

                // Remote PC / agent tool execution and progress card.
                let live_tool_running =
                    is_streaming_here && !self.remote_status.current_tool.is_empty();
                let has_non_search_tools = msg
                    .tool_activities
                    .iter()
                    .any(|act| !is_passive_web_search_activity(act));
                let visible_tools: Vec<(usize, &crate::ipc::RemoteToolActivity)> =
                    if is_streaming_here || has_non_search_tools {
                        msg.tool_activities.iter().enumerate().collect()
                    } else {
                        msg.tool_activities
                            .iter()
                            .enumerate()
                            .filter(|(_, act)| {
                                !is_passive_web_search_activity(act)
                                    || !act.search_results.is_empty()
                                    || !act.command.is_empty()
                                    || !act.output.is_empty()
                            })
                            .collect()
                    };
                // Show total wall-clock agent turn duration (base + live elapsed while working),
                // never a misleading sum of individual local file/command tool durations.
                let (effective_duration_ms, is_working_live) =
                    self.live_work_duration_ms(msg, is_last);
                let viewed_images_total: usize = visible_tools
                    .iter()
                    .map(|(_, a)| a.viewed_images.len())
                    .sum();
                let show_status_text = !msg.status_text.is_empty()
                    && (is_streaming_here || !is_passive_web_search_status(&msg.status_text));
                let has_tools = live_tool_running
                    || !visible_tools.is_empty()
                    || show_status_text
                    || effective_duration_ms >= 1000;
                if has_tools {
                    let blocked_count = visible_tools
                        .iter()
                        .filter(|(_, a)| a.policy_blocked)
                        .count();
                    let has_policy_blocked = blocked_count > 0;
                    let show_tools_expanded = msg.tools_expanded.unwrap_or(live_tool_running);
                    let tools_count_label: String = if !visible_tools.is_empty() {
                        let n = visible_tools.len();
                        match loc {
                            crate::i18n::Locale::Ko => {
                                if has_policy_blocked {
                                    crate::i18n::ko_fmt2("tools_blocked", &n.to_string(), &blocked_count.to_string())
                                } else {
                                    crate::i18n::ko_fmt1("tools_used", &n.to_string())
                                }
                            }
                            crate::i18n::Locale::En => {
                                if has_policy_blocked {
                                    format!(
                                        "Used {n} {} · {blocked_count} policy blocked",
                                        if n == 1 { "tool" } else { "tools" }
                                    )
                                } else if n == 1 {
                                    "Used 1 tool".into()
                                } else {
                                    format!("Used {n} tools")
                                }
                            }
                            crate::i18n::Locale::Ja => {
                                if has_policy_blocked {
                                    format!("ツール {n}件 · ポリシーブロック {blocked_count}件")
                                } else {
                                    format!("ツール {n}件を使用")
                                }
                            }
                            crate::i18n::Locale::Zh => {
                                if has_policy_blocked {
                                    format!("使用 {n} 个工具 · 策略拦截 {blocked_count} 个")
                                } else {
                                    format!("已使用 {n} 个工具")
                                }
                            }
                            crate::i18n::Locale::Ru => {
                                if has_policy_blocked {
                                    format!("Инструментов: {n} · заблокировано политикой: {blocked_count}")
                                } else {
                                    format!("Использовано инструментов: {n}")
                                }
                            }
                        }
                    } else if show_status_text {
                        truncate_single_line(msg.status_text.trim(), 52)
                    } else if live_tool_running {
                        truncate_single_line(self.remote_status.current_tool.trim(), 52)
                    } else {
                        String::new()
                    };

                    let duration_prefix = if effective_duration_ms >= 1000 {
                        format!(
                            "{} {}",
                            t(loc, "Worked for"),
                            format_duration_human(effective_duration_ms, loc)
                        )
                    } else {
                        String::new()
                    };
                    let summary_label: String = match (
                        !duration_prefix.is_empty(),
                        !tools_count_label.is_empty(),
                    ) {
                        (true, true) => format!("{duration_prefix} · {tools_count_label}"),
                        (true, false) => duration_prefix,
                        (false, true) => tools_count_label,
                        (false, false) => t(loc, "Show tool activity").to_string(),
                    };

                    let current_activity: Option<String> = if live_tool_running {
                        let cur = self.remote_status.current_tool.trim();
                        (!cur.is_empty()).then(|| cur.to_string())
                    } else {
                        None
                    }
                    .or_else(|| {
                        if show_status_text {
                            let st = msg.status_text.trim();
                            (!st.is_empty()).then(|| st.to_string())
                        } else {
                            None
                        }
                    })
                    .or_else(|| {
                        visible_tools.last().and_then(|(_, a)| {
                            let label = if !a.detail.trim().is_empty() {
                                a.detail.trim()
                            } else if !a.explanation.trim().is_empty() {
                                a.explanation.trim()
                            } else if !a.summary.trim().is_empty() {
                                a.summary.trim()
                            } else {
                                a.name.trim()
                            };
                            (!label.is_empty()).then(|| label.to_string())
                        })
                    });

                    if !show_tools_expanded {
                        content = self.push_tools_collapsed(
                            content, idx, msg, &visible_tools, viewed_images_total,
                            live_tool_running, has_policy_blocked, show_status_text,
                            effective_duration_ms, &summary_label, current_activity.as_deref(),
                            is_streaming_here || is_working_live,
                        );
                    } else {
                        content = self.push_tools_expanded(
                            content, idx, msg, &visible_tools, viewed_images_total,
                            live_tool_running || is_working_live, has_policy_blocked,
                            show_status_text, summary_label,
                        );
                    }
                }
                if msg.thoughts_expanded && !msg.thoughts.is_empty() {
                    let thought_box = container(
                        text(&msg.thoughts)
                            .size(13)
                            .line_height(text::LineHeight::Relative(1.58))
                            .color(text_secondary)
                            .wrapping(text::Wrapping::WordOrGlyph),
                    )
                    .padding([12, 16])
                    .width(Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_thought)),
                        border: Border {
                            radius: 12.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    });
                    content = content.push(thought_box);
                }

                let (c, has_body) = self.push_model_body(content, idx, msg, is_streaming_here, live_tool_running, visible_tools.is_empty(), is_last);
                let content = self.push_model_footer(c, idx, msg, is_streaming_here, has_body, is_last);
                container(content).padding(4).width(Fill).into()
            }
        }
    }

    /// Computes the displayed wall-clock work duration (ms) for a model turn and whether
    /// the agent is currently actively working (streaming, background stream, or running bg task).
    pub(crate) fn live_work_duration_ms(&self, msg: &ChatMessage, is_last: bool) -> (i64, bool) {
        let base_ms = msg.duration_ms.max(0);
        if !is_last || msg.role != Role::Model {
            return (base_ms, false);
        }
        if self.is_streaming {
            let live_ms = self
                .stream_started_at
                .map(|s| s.elapsed().as_millis() as i64)
                .unwrap_or(0);
            return (base_ms.saturating_add(live_ms), true);
        }
        if let Some(cid) = self.active_conv_id.as_deref() {
            if let Some(bg) = self
                .bg_streams
                .values()
                .find(|bg| bg.conv_id.as_deref() == Some(cid))
            {
                let live_ms = bg
                    .started_at
                    .map(|s| s.elapsed().as_millis() as i64)
                    .unwrap_or(0);
                return (base_ms.saturating_add(live_ms), true);
            }
            let running_tasks = self.inspector.running_tasks_for(cid);
            if !running_tasks.is_empty() {
                if let Some((ended_cid, ended_at)) = &self.last_stream_ended_at
                    && ended_cid == cid
                {
                    let extra_ms = ended_at.elapsed().as_millis() as i64;
                    return (base_ms.saturating_add(extra_ms), true);
                }
                let now_unix = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let bg_elapsed_ms = running_tasks
                    .iter()
                    .filter(|t| t.started_at_unix > 0)
                    .map(|t| (now_unix - t.started_at_unix).max(0).saturating_mul(1000))
                    .max()
                    .unwrap_or(0);
                return (base_ms.max(bg_elapsed_ms), true);
            }
        }
        (base_ms, false)
    }
}

