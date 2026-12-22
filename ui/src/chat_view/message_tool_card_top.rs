#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn view_tool_card_expanded<'a>(
        &'a self,
        act: &'a crate::ipc::RemoteToolActivity,
        mcp_info: Option<&crate::tool_inspector::McpDisplayInfo>,
        is_shell_tool: bool,
        is_mcp_tool: bool,
        is_image_tool: bool,
        is_search_tool: bool,
        is_file_edit: bool,
        idx: usize,
        tool_idx: usize,
        detail_owned: String,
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
                                let mut term_col = column![].spacing(6).width(Fill);

                                // Header row: Shell / MCP / Web search / tool label + Copy command button
                                let card_header_label: String = if is_shell_tool {
                                    t(loc, "Shell").to_string()
                                } else if let Some(info) = mcp_info
                                    && !info.headline.is_empty()
                                {
                                    info.headline.clone()
                                } else if is_mcp_tool {
                                    t(loc, "MCP tool").to_string()
                                } else if is_image_tool {
                                    t(loc, "Viewed image").to_string()
                                } else if is_search_tool {
                                    t(loc, "Web search").to_string()
                                } else if !act.tool_name.is_empty() {
                                    act.tool_name.clone()
                                } else {
                                    act.name.clone()
                                };
                                let mut term_hdr = row![
                                    text(card_header_label)
                                        .size(11.5)
                                        .font(font_medium())
                                        .color(text_muted),
                                    space::horizontal(),
                                ]
                                .align_y(Alignment::Center)
                                .width(Fill);

                                let has_copyable_cmd =
                                    !act.command.is_empty() || !detail_owned.is_empty();
                                if has_copyable_cmd {
                                    let cmd_copy_tip = if is_search_tool {
                                        t(loc, "Copy query")
                                    } else {
                                        t(loc, "Copy command")
                                    };
                                    let copy_cmd_btn = tooltip(
                                        button(Icon::Copy.view(13.0, text_secondary))
                                            .on_press(Message::CopyToolCommand(idx, tool_idx))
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
                                            text(cmd_copy_tip).size(11.5).color(text_primary),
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
                                    );
                                    term_hdr = term_hdr.push(copy_cmd_btn);
                                }
                                term_col = term_col.push(term_hdr);

                                // Command line block (structured MCP request, file edit diff, or shell command)
                                if let Some(info) = mcp_info
                                    && (!info.meta_fields.is_empty()
                                        || info.prompt.is_some()
                                        || info.raw_args_json.is_some())
                                {
                                    term_col = term_col.push(
                                        crate::tool_inspector::view_mcp_structured_request(
                                            info, pal, loc,
                                        ),
                                    );
                                } else if is_file_edit
                                    && crate::tool_inspector::looks_like_diff(&act.command)
                                {
                                    if let Some(target_file) =
                                        crate::tool_inspector::extract_edit_target_file(act)
                                    {
                                        term_col = term_col.push(
                                            row![
                                                text(target_file.clone())
                                                    .size(11.5)
                                                    .font(font_mono())
                                                    .color(text_secondary)
                                                    .width(Fill),
                                                button(Icon::Copy.view(12.0, text_secondary))
                                                    .on_press(Message::CopyText(target_file))
                                                    .padding([2, 4])
                                                    .style(move |_, status| {
                                                        ghost_btn_style(
                                                            status,
                                                            bg_hover,
                                                            text_secondary,
                                                            5.0,
                                                        )
                                                    }),
                                            ]
                                            .spacing(6)
                                            .align_y(Alignment::Center)
                                            .width(Fill),
                                        );
                                    }
                                    let diff_scroll = scrollable(
                                        crate::tool_inspector::view_diff_block(
                                            &act.command,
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
                                        container(diff_scroll).max_height(240.0).width(Fill),
                                    );
                                } else if !act.command.is_empty() {
                                    let cmd_display = if is_shell_tool {
                                        format!("$ {}", act.command)
                                    } else {
                                        act.command.clone()
                                    };
                                    term_col = term_col.push(
                                        scrollable(
                                            text(cmd_display)
                                                .size(12.0)
                                                .font(font_mono())
                                                .color(text_primary),
                                        )
                                        .direction(scrollable::Direction::Horizontal(
                                            scrollable::Scrollbar::new()
                                                .width(4)
                                                .scroller_width(4),
                                        ))
                                        .style(move |_, status| {
                                            AppTheme::subtle_scrollable_style_with_fg(
                                                text_primary,
                                                status,
                                            )
                                        })
                                        .width(Fill),
                                    );
                                } else if !detail_owned.is_empty() && !is_image_tool {
                                    term_col = term_col.push(
                                        text(detail_owned.clone())
                                            .size(12.0)
                                            .color(text_primary)
                                            .wrapping(text::Wrapping::WordOrGlyph),
                                    );
                                }

                                // Viewed images preview + path copy
                                if !act.viewed_images.is_empty() {
                                    let mut imgs_col = column![].spacing(6).width(Fill);
                                    for img_path in &act.viewed_images {
                                        let file_label = std::path::Path::new(img_path)
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or_else(|| img_path.clone());
                                        let img_cache_key = crate::markdown_view::local_image_cache_key(
                                            std::path::Path::new(img_path),
                                        );
                                        let open_url = encode_file_url(img_path);
                                        let preview_msg = Message::OpenImagePreview {
                                            cache_key: img_cache_key.clone(),
                                            title: file_label.clone(),
                                            source_url: open_url.clone(),
                                        };
                                        let path_open_btn = button(
                                            row![
                                                Icon::Image.view(13.0, accent),
                                                text(file_label)
                                                    .size(12.0)
                                                    .font(font_medium())
                                                    .color(text_primary),
                                                text(truncate_single_line(img_path, 60))
                                                    .size(11.0)
                                                    .color(text_muted),
                                            ]
                                            .spacing(6)
                                            .align_y(Alignment::Center),
                                        )
                                        .on_press(preview_msg.clone())
                                        .padding([3, 6])
                                        .style(move |_, status| {
                                            ghost_btn_style(status, bg_hover, text_primary, 6.0)
                                        });
                                        let path_row = row![
                                            path_open_btn,
                                            space::horizontal(),
                                            tooltip(
                                                button(Icon::Copy.view(12.5, text_secondary))
                                                    .on_press(Message::CopyText(img_path.clone()))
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
                                                    text(t(loc, "Copy path"))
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
                                        .spacing(6)
                                        .align_y(Alignment::Center)
                                        .width(Fill);
                                        imgs_col = imgs_col.push(path_row);

                                        if let Some(handle) =
                                            self.library_image_cache.get(&img_cache_key)
                                        {
                                            let thumb = iced::widget::image(handle.clone())
                                                .width(Length::Fixed(180.0))
                                                .height(Length::Shrink)
                                                .content_fit(iced::ContentFit::Contain);
                                            imgs_col = imgs_col.push(
                                                button(
                                                    container(thumb)
                                                        .max_height(200.0)
                                                        .padding(3)
                                                        .style(move |_| container::Style {
                                                            background: Some(Background::Color(
                                                                bg_thought,
                                                            )),
                                                            border: Border {
                                                                radius: 8.0.into(),
                                                                width: 1.0,
                                                                color: border_subtle,
                                                            },
                                                            ..container::Style::default()
                                                        }),
                                                )
                                                .on_press(preview_msg)
                                                .padding(0)
                                                .style(move |_, status| {
                                                    ghost_btn_style(
                                                        status,
                                                        bg_hover,
                                                        text_primary,
                                                        8.0,
                                                    )
                                                }),
                                            );
                                        }
                                    }
                                    term_col = term_col.push(imgs_col);
                                }

        let term_card = self.push_tool_card_output(term_col, act, mcp_info, is_mcp_tool, is_file_edit, idx, tool_idx);
                                let card_el: Element<'a, Message> = (
                                    container(term_card)
                                        .padding(Padding {
                                            top: 2.0,
                                            right: 2.0,
                                            bottom: 4.0,
                                            left: 16.0,
                                        })
                                        .width(Fill)
        ).into();
        card_el
    }
}
