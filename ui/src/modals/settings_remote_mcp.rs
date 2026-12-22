#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_settings_remote_mcp_and_log(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_thought = pal.bg_thought;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let success = pal.success;
        let danger = pal.danger;

        let rs = &self.remote_status;
        let mut mcp_log_col = column![].spacing(10);
        // MCP server chips
        if !rs.mcp_servers.is_empty() {
            let mcp_chips: Vec<Element<'_, Message>> = rs
                .mcp_servers
                .iter()
                .map(|srv| {
                    let name = if !srv.display_name.is_empty() {
                        srv.display_name.as_str()
                    } else {
                        srv.server_id.as_str()
                    };
                    let dot_c = if srv.enabled { success } else { text_muted };
                    container(
                        row![
                            container(space::horizontal())
                                .width(Length::Fixed(6.0))
                                .height(Length::Fixed(6.0))
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(dot_c)),
                                    border: Border {
                                        radius: 3.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                            text(name).size(11.5).color(text_primary),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    )
                    .padding([3, 9])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 10.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    })
                    .into()
                })
                .collect();
            let mut mcp_rows = column![].spacing(6);
            for chunk in chunk_elements(mcp_chips, 3) {
                mcp_rows = mcp_rows.push(row(chunk).spacing(6).align_y(Alignment::Center));
            }
            mcp_log_col = mcp_log_col.push(
                column![
                    text(t(loc, "Connected MCP servers"))
                        .size(12.5)
                        .font(font_semibold())
                        .color(text_strong),
                    mcp_rows,
                ]
                .spacing(5),
            );
        }

        // Recent remote tool execution log (latest 6 entries, excluding internal state-change events)
        let tool_events: Vec<_> = rs
            .recent_events
            .iter()
            .rev()
            .filter(|ev| ev.tool_name != "remote_session" && ev.phase != "status_changed")
            .take(6)
            .collect();
        if !tool_events.is_empty() {
            let mut log_col = column![
                text(t(loc, "Recent remote tool activity"))
                    .size(12.5)
                    .font(font_semibold())
                    .color(text_strong),
            ]
            .spacing(4);
            for ev in tool_events {
                let ev_dot = if !ev.error.is_empty() {
                    danger
                } else if ev.phase == "started" {
                    accent
                } else {
                    success
                };
                let mut detail = String::new();
                if !ev.args_brief.is_empty() {
                    detail.push_str(&truncate_single_line(&ev.args_brief, 34));
                }
                if !ev.error.is_empty() {
                    if !detail.is_empty() {
                        detail.push_str(" · ");
                    }
                    detail.push_str(&truncate_single_line(&ev.error, 28));
                } else if ev.duration_ms > 0 {
                    if !detail.is_empty() {
                        detail.push_str(" · ");
                    }
                    detail.push_str(&format!("{}ms", ev.duration_ms));
                }
                log_col = log_col.push(
                    container(
                        row![
                            container(space::horizontal())
                                .width(Length::Fixed(6.0))
                                .height(Length::Fixed(6.0))
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(ev_dot)),
                                    border: Border {
                                        radius: 3.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                            text(&ev.tool_name)
                                .size(12)
                                .font(font_medium())
                                .color(text_strong),
                            text(detail).size(11.5).color(text_secondary),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([5, 9])
                    .width(Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_thought)),
                        border: Border {
                            radius: 8.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }),
                );
            }
            mcp_log_col = mcp_log_col.push(log_col);
        }

        mcp_log_col.into()
    }
}
