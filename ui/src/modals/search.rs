#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(crate) fn view_search_modal(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_popover = pal.bg_popover;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let bg_active = pal.bg_active;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;

        let backdrop = mouse_area(
            container(space::horizontal())
                .width(Fill)
                .height(Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.28))),
                    ..container::Style::default()
                }),
        )
        .on_press(Message::CloseSearchModal);

        let search_in = text_input(
            t(loc, "Search conversation titles or messages and press Enter..."),
            &self.search_query,
        )
            .id(SEARCH_INPUT_ID)
            .on_input(Message::SearchQueryChanged)
            .on_submit(Message::SubmitServerSearch)
            .size(14.5)
            .padding([9, 10])
            .style(move |_, _| text_input::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: Border::default(),
                icon: text_secondary,
                placeholder: text_muted,
                value: text_primary,
                selection: bg_active,
            });

        let search_btn_content: Element<'_, Message> = if self.search_loading {
            crate::loading::inline_button(
                pal,
                self.loading_phase,
                t(loc, "Searching..."),
                12.5,
                accent,
            )
        } else {
            text(t(loc, "Search messages"))
                .size(12.5)
                .font(font_medium())
                .color(accent)
                .into()
        };

        let top_bar = container(
            row![
                Icon::Search.view(17.0, text_secondary),
                search_in,
                button(search_btn_content)
                    .on_press(Message::SubmitServerSearch)
                    .padding([6, 11])
                    .style(move |_, status| ghost_btn_style(status, accent_soft, accent, 12.0)),
                button(container(Icon::Close.view(15.0, text_secondary)).center(Fill))
                    .on_press(Message::CloseSearchModal)
                    .padding(0)
                    .width(Length::Fixed(28.0))
                    .height(Length::Fixed(28.0))
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 14.0)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([8, 12])
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_chip)),
            border: Border {
                radius: 14.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });

        let mut results = column![].spacing(4);

        if self.search_loading && self.search_hits.is_empty() {
            results = results
                .push(
                    container(
                        text(t(loc, "Server full-text search results"))
                            .size(11.5)
                            .font(font_semibold())
                            .color(accent),
                    )
                    .padding([6, 8]),
                )
                .push(crate::loading::search_hits(pal, self.loading_phase));
        } else if !self.search_hits.is_empty() {
            results = results.push(
                container(
                    text(t(loc, "Server full-text search results"))
                        .size(11.5)
                        .font(font_semibold())
                        .color(accent),
                )
                .padding([6, 8]),
            );
            for hit in self.search_hits.iter().take(15) {
                let mut col = column![
                    text(if hit.title.is_empty() {
                        hit.conversation_id.as_str()
                    } else {
                        hit.title.as_str()
                    })
                    .size(13.5)
                    .font(font_medium())
                    .color(text_strong),
                ]
                .spacing(2);
                if !hit.snippet.is_empty() {
                    col = col.push(
                        text(truncate_single_line(&hit.snippet, 72))
                            .size(12)
                            .color(text_secondary),
                    );
                }
                results = results.push(
                    button(col)
                        .on_press(Message::SelectSearchHit(
                            hit.conversation_id.clone(),
                            hit.title.clone(),
                            hit.request_id.clone(),
                        ))
                        .width(Fill)
                        .padding([9, 12])
                        .style(move |_, status| {
                            ghost_btn_style(status, bg_hover, text_primary, 12.0)
                        }),
                );
            }
        }

        let q_lower = self.search_query.trim().to_lowercase();
        let local_matches: Vec<&ConversationSummary> = self
            .conversations
            .iter()
            .filter(|c| {
                q_lower.is_empty()
                    || c.title.to_lowercase().contains(&q_lower)
                    || c.conversation_id.to_lowercase().contains(&q_lower)
            })
            .take(15)
            .collect();

        results = results.push(
            container(
                text(if q_lower.is_empty() {
                    t(loc, "Recent chats")
                } else {
                    t(loc, "Matching local conversations")
                })
                .size(11.5)
                .font(font_semibold())
                .color(text_muted),
            )
            .padding([6, 8]),
        );

        for c in local_matches {
            results = results.push(
                button(
                    row![
                        text(truncate_single_line(&c.title, 54))
                            .size(13.5)
                            .color(text_primary),
                        space::horizontal(),
                        if c.pinned {
                            Element::from(Icon::Pin.view(12.0, text_muted))
                        } else if c.is_agent_chat {
                            Element::from(text(t(loc, "Tasks")).size(11).color(accent))
                        } else {
                            Element::from(space::horizontal().width(Length::Fixed(1.0)))
                        },
                    ]
                    .align_y(Alignment::Center),
                )
                .on_press(Message::SelectConversation(
                    c.conversation_id.clone(),
                    c.title.clone(),
                ))
                .width(Fill)
                .padding([8, 12])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 12.0)),
            );
        }

        let scroll = scrollable(results)
            .height(Length::Fixed(380.0))
            .width(Fill)
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::default().width(4).scroller_width(4),
            ))
            .style(move |_, status| AppTheme::subtle_scrollable_style_with_fg(text_primary, status));

        let mut card_col = column![top_bar].spacing(10);
        if self.search_loading {
            card_col = card_col.push(crate::loading::top_bar(pal, self.loading_phase));
        }
        card_col = card_col.push(scroll);

        let card = container(card_col)
            .width(Length::Fixed(560.0))
            .padding(14)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_popover)),
                border: Border {
                    radius: 20.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.24),
                    offset: Vector::new(0.0, 12.0),
                    blur_radius: 36.0,
                },
                ..container::Style::default()
            });

        stack![backdrop, container(card).center(Fill)]
            .width(Fill)
            .height(Fill)
            .into()
    }

}
