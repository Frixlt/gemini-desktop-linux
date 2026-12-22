#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_tool_card_output<'a>(
        &'a self,
        mut term_col: iced::widget::Column<'a, Message>,
        act: &'a crate::ipc::RemoteToolActivity,
        _mcp_info: Option<&crate::tool_inspector::McpDisplayInfo>,
        is_mcp_tool: bool,
        is_file_edit: bool,
        idx: usize,
        tool_idx: usize,
    ) -> Element<'a, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let bg_thought = pal.bg_thought;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let success = pal.success;
        let error_color = pal.danger;
        let bg_term = pal.bg_code;
                                // Search result chips (clickable URLs or matched file paths)
                                if !act.search_results.is_empty() {
                                    let mut chip_row =
                                        row![].spacing(6).align_y(Alignment::Center);
                                    for res in &act.search_results {
                                        let is_url = res.starts_with("http://")
                                            || res.starts_with("https://");
                                        let chip_label = if is_url {
                                            let stripped = res
                                                .trim_start_matches("https://")
                                                .trim_start_matches("http://");
                                            truncate_single_line(stripped, 34)
                                        } else {
                                            let fname = std::path::Path::new(res)
                                                .file_name()
                                                .map(|n| n.to_string_lossy().to_string())
                                                .unwrap_or_else(|| res.clone());
                                            truncate_single_line(&fname, 30)
                                        };
                                        let msg_action = if is_url {
                                            Message::OpenExternalUrl(res.clone())
                                        } else {
                                            Message::CopyText(res.clone())
                                        };
                                        chip_row = chip_row.push(
                                            button(
                                                row![
                                                    Icon::Search.view(11.5, accent),
                                                    text(chip_label)
                                                        .size(11.5)
                                                        .color(text_primary),
                                                ]
                                                .spacing(5)
                                                .align_y(Alignment::Center),
                                            )
                                            .on_press(msg_action)
                                            .padding([4, 9])
                                            .style(move |_, status| {
                                                let hovered =
                                                    matches!(status, button::Status::Hovered);
                                                button::Style {
                                                    background: Some(Background::Color(
                                                        if hovered { bg_hover } else { bg_thought },
                                                    )),
                                                    text_color: text_primary,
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
                                    term_col = term_col.push(chip_row.wrap());
                                }

                                // Output / logs block with dedicated Copy output button
                                if !act.output.is_empty() {
                                    let out_hdr = row![
                                        container(space::horizontal())
                                            .height(Length::Fixed(1.0))
                                            .width(Fill)
                                            .style(move |_| container::Style {
                                                background: Some(Background::Color(border_subtle)),
                                                ..container::Style::default()
                                            }),
                                        tooltip(
                                            button(Icon::Copy.view(13.0, text_secondary))
                                                .on_press(Message::CopyToolOutput(idx, tool_idx))
                                                .padding([3, 6])
                                                .style(move |_, status| {
                                                    ghost_btn_style(
                                                        status,
                                                        bg_hover,
                                                        text_primary,
                                                        6.0,
                                                    )
                                                }),
                                            container(
                                                text(t(loc, "Copy output"))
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
                                    ]
                                    .spacing(8)
                                    .align_y(Alignment::Center)
                                    .width(Fill);
                                    term_col = term_col.push(out_hdr);

                                    if is_file_edit && crate::tool_inspector::looks_like_diff(&act.output) {
                                        let out_scroll = scrollable(
                                            crate::tool_inspector::view_diff_block(
                                                &act.output,
                                                pal,
                                                loc,
                                            ),
                                        )
                                        .direction(scrollable::Direction::Vertical(
                                            scrollable::Scrollbar::new()
                                                .width(5)
                                                .scroller_width(5),
                                        ))
                                        .style(move |_, status| {
                                            AppTheme::subtle_scrollable_style_with_fg(
                                                text_primary,
                                                status,
                                            )
                                        })
                                        .width(Fill)
                                        .height(Length::Shrink);
                                        term_col = term_col.push(
                                            container(out_scroll).max_height(260.0).width(Fill),
                                        );
                                    } else if is_mcp_tool {
                                        let (mcp_hdr, mcp_body) =
                                            crate::tool_inspector::format_mcp_output_preview(
                                                &act.output,
                                                loc,
                                            );
                                        if let Some(hdr) = mcp_hdr {
                                            term_col = term_col.push(
                                                text(hdr)
                                                    .size(11.5)
                                                    .font(font_medium())
                                                    .color(text_muted),
                                            );
                                        }
                                        let out_scroll = scrollable(
                                            text(mcp_body)
                                                .size(11.5)
                                                .font(font_mono())
                                                .line_height(text::LineHeight::Relative(1.42))
                                                .color(text_secondary)
                                                .wrapping(text::Wrapping::WordOrGlyph),
                                        )
                                        .direction(scrollable::Direction::Vertical(
                                            scrollable::Scrollbar::new()
                                                .width(5)
                                                .scroller_width(5),
                                        ))
                                        .style(move |_, status| {
                                            AppTheme::subtle_scrollable_style_with_fg(
                                                text_primary,
                                                status,
                                            )
                                        })
                                        .width(Fill)
                                        .height(Length::Shrink);
                                        term_col = term_col.push(
                                            container(out_scroll).max_height(260.0).width(Fill),
                                        );
                                    } else {
                                        let out_scroll = scrollable(
                                            text(act.output.clone())
                                                .size(11.5)
                                                .font(font_mono())
                                                .line_height(text::LineHeight::Relative(1.42))
                                                .color(text_secondary),
                                        )
                                        .direction(scrollable::Direction::Both {
                                            vertical: scrollable::Scrollbar::new()
                                                .width(5)
                                                .scroller_width(5),
                                            horizontal: scrollable::Scrollbar::new()
                                                .width(5)
                                                .scroller_width(5),
                                        })
                                        .style(move |_, status| {
                                            AppTheme::subtle_scrollable_style_with_fg(
                                                text_primary,
                                                status,
                                            )
                                        })
                                        .width(Fill)
                                        .height(Length::Shrink);
                                        term_col = term_col.push(
                                            container(out_scroll).max_height(220.0).width(Fill),
                                        );
                                    }
                                }

                                // Footer: ✓ Успех / ✕ Ошибка
                                let status_row = row![
                                    space::horizontal(),
                                    if act.failed {
                                        row![
                                            Icon::Close.view(12.0, error_color),
                                            text(t(loc, "Failed"))
                                                .size(11.5)
                                                .color(error_color),
                                        ]
                                        .spacing(4)
                                        .align_y(Alignment::Center)
                                    } else {
                                        row![
                                            Icon::Check.view(12.0, success),
                                            text(t(loc, "Success"))
                                                .size(11.5)
                                                .color(text_secondary),
                                        ]
                                        .spacing(4)
                                        .align_y(Alignment::Center)
                                    },
                                ]
                                .width(Fill);
                                term_col = term_col.push(status_row);

                                let term_card = container(term_col)
                                    .padding([9, 12])
                                    .width(Fill)
                                    .style(move |_| container::Style {
                                        background: Some(Background::Color(bg_term)),
                                        border: Border {
                                            radius: 10.0.into(),
                                            width: 1.0,
                                            color: border_subtle,
                                        },
                                        ..container::Style::default()
                                    });
        term_card.into()
    }
}
