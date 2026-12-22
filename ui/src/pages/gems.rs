#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    /// Gems hub page (`More -> Gems`): My Gems + official Gems card grid.
    pub(crate) fn view_gems_hub(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;

        let header = column![
            row![
                Icon::Gem.view(24.0, accent),
                text("Gems")
                    .size(26)
                    .font(font_semibold())
                    .color(text_strong),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(t(
                loc,
                "Choose a custom Gemini assistant tailored for a specific task.",
            ))
            .size(13)
            .color(text_secondary),
        ]
        .spacing(4);

        let mut grid = column![].spacing(12);
        if self.bots.is_empty() {
            if self.bots_loading {
                grid = grid.push(crate::loading::gems_grid(pal, self.loading_phase));
            } else {
                grid = grid.push(
                    container(
                        text(t(loc, "No Gems available."))
                            .size(13.5)
                            .color(text_secondary),
                    )
                    .padding(24)
                    .width(Fill)
                    .style(move |_| card_style(bg_composer, border_subtle)),
                );
            }
        } else {
            for pair in self.bots.chunks(2) {
                let mut r = row![].spacing(12).width(Fill);
                for bot in pair {
                    let tag = if bot.is_custom {
                        t(loc, "My Gems")
                    } else {
                        t(loc, "By Google")
                    };
                    r = r.push(
                        button(
                            column![
                                row![
                                    container(Icon::Gem.view(17.0, accent))
                                        .width(Length::Fixed(34.0))
                                        .height(Length::Fixed(34.0))
                                        .align_x(Alignment::Center)
                                        .align_y(Alignment::Center)
                                        .style(move |_| container::Style {
                                            background: Some(Background::Color(accent_soft)),
                                            border: Border {
                                                radius: 10.0.into(),
                                                ..Border::default()
                                            },
                                            ..container::Style::default()
                                        }),
                                    space::horizontal(),
                                    container(text(tag).size(11).color(text_secondary))
                                        .padding([2, 8])
                                        .style(move |_| container::Style {
                                            background: Some(Background::Color(bg_chip)),
                                            border: Border {
                                                radius: 8.0.into(),
                                                ..Border::default()
                                            },
                                            ..container::Style::default()
                                        }),
                                ]
                                .align_y(Alignment::Center),
                                text(&bot.name)
                                    .size(15)
                                    .font(font_semibold())
                                    .color(text_strong),
                                text(truncate_single_line(&bot.description, 88))
                                    .size(12.5)
                                    .color(text_secondary)
                                    .wrapping(text::Wrapping::WordOrGlyph),
                            ]
                            .spacing(8),
                        )
                        .on_press(Message::SwitchSection(ActiveSection::Gem(bot.id.clone())))
                        .padding(16)
                        .width(Fill)
                        .style(move |_, status| {
                            let h = matches!(status, button::Status::Hovered);
                            button::Style {
                                background: Some(Background::Color(if h {
                                    bg_hover
                                } else {
                                    bg_composer
                                })),
                                text_color: text_primary,
                                border: Border {
                                    radius: 16.0.into(),
                                    width: 1.0,
                                    color: border_subtle,
                                },
                                ..button::Style::default()
                            }
                        }),
                    );
                }
                if pair.len() == 1 {
                    r = r.push(space::horizontal().width(Fill));
                }
                grid = grid.push(r);
            }
        }

        self.wrap_section_page(column![header, grid].spacing(18))
    }

    /// Individual Gem landing page.
    pub(crate) fn view_gem_landing(&self, bot_id: &str) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;

        let Some(bot) = self.find_bot(bot_id) else {
            if self.bots_loading {
                return self.wrap_section_page(column![crate::loading::gem_landing(
                    pal,
                    self.loading_phase
                )]);
            }
            return self.wrap_section_page(column![
                text(t(loc, "Selected Gem could not be found."))
                    .size(15)
                    .color(text_secondary),
            ]);
        };

        let header = row![
            column![
                row![
                    Icon::Gem.view(22.0, accent),
                    text(&bot.name)
                        .size(26)
                        .font(font_semibold())
                        .color(text_strong),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                text(&bot.description).size(13.5).color(text_secondary),
            ]
            .spacing(6),
            space::horizontal(),
            button(text(t(loc, "All Gems")).size(12.5).color(text_secondary))
                .on_press(Message::SwitchSection(ActiveSection::GemsHub))
                .padding([6, 12])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 10.0)),
        ]
        .align_y(Alignment::Center);

        let mut starters_col = column![].spacing(10);
        let list: Vec<String> = if bot.starters.is_empty() {
            vec![match loc {
                Locale::Ko => crate::i18n::ko_fmt1("gem_help_prompt", &bot.name),
                Locale::En => {
                    format!("Show me examples of how you can help me as {}.", bot.name)
                }
                Locale::Ja => {
                    format!("{} としてどのようにサポートできるか例を教えてください。", bot.name)
                }
                Locale::Zh => {
                    format!("请举例说明作为 {} 你能如何帮助我。", bot.name)
                }
                Locale::Ru => {
                    format!("Покажи примеры, чем ты можешь помочь мне в роли «{}».", bot.name)
                }
            }]
        } else {
            bot.starters.clone()
        };
        for st in list {
            let prompt_clone = st.clone();
            starters_col = starters_col.push(
                button(
                    row![
                        Icon::Sparkle.view(15.0, accent),
                        text(st)
                            .size(13.5)
                            .color(text_primary)
                            .wrapping(text::Wrapping::WordOrGlyph),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::StartBotPrompt(bot.id.clone(), prompt_clone))
                .padding([13, 16])
                .width(Fill)
                .style(move |_, status| {
                    let h = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(Background::Color(if h { bg_hover } else { bg_composer })),
                        text_color: text_primary,
                        border: Border {
                            radius: 14.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..button::Style::default()
                    }
                }),
            );
        }

        let start_chat_btn = button(
            row![
                Icon::NewChat.view(14.0, accent),
                text(t(loc, "Start chatting with this Gem"))
                    .size(13)
                    .font(font_medium())
                    .color(accent),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .on_press(Message::StartBotChat(bot.id.clone()))
        .padding([9, 15])
        .style(move |_, status| {
            let h = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if h { bg_hover } else { accent_soft })),
                text_color: accent,
                border: Border {
                    radius: 14.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        });

        self.wrap_section_page(column![header, starters_col, start_chat_btn].spacing(18))
    }

}
