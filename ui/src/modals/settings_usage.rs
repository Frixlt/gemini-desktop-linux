#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_settings_usage_card(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_chip = pal.bg_chip;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let success = pal.success;
        let danger = pal.danger;

        // Usage limits card (core section from the official settings screen)
        let mut usage_col = column![
            row![
                text(t(loc, "Usage limits"))
                    .size(13)
                    .font(font_semibold())
                    .color(text_strong),
                space::horizontal(),
                text(if self.profile.tier.is_empty() {
                    "Gemini"
                } else {
                    self.profile.tier.as_str()
                })
                .size(11.5)
                .color(accent),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(8);

        if let Some(u) = &self.usage_info {
            if u.buckets.is_empty() {
                usage_col = usage_col.push(
                    text(t(loc, "No usage limit buckets to display."))
                        .size(12)
                        .color(text_muted),
                );
            } else {
                for b in &u.buckets {
                    let ratio = b.used_ratio.clamp(0.0, 1.0);
                    let pct = (ratio * 100.0).round() as i32;
                    let fill_portion = ((ratio * 100.0).round() as u16).max(if ratio > 0.0 { 2 } else { 0 });
                    let empty_portion = 100u16.saturating_sub(fill_portion);
                    let reset_label = format_reset_time(b.reset_at_unix, loc);
                    let bar_color = if ratio >= 0.85 { danger } else { accent };
                    let mut bar_row = row![].width(Fill).height(Length::Fixed(6.0));
                    if fill_portion > 0 {
                        bar_row = bar_row.push(
                            container(space::horizontal())
                                .width(Length::FillPortion(fill_portion))
                                .height(Fill)
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(bar_color)),
                                    border: Border {
                                        radius: 3.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                        );
                    }
                    if empty_portion > 0 {
                        bar_row = bar_row.push(
                            container(space::horizontal())
                                .width(Length::FillPortion(empty_portion))
                                .height(Fill),
                        );
                    }
                    let bar_track = container(bar_row)
                        .width(Fill)
                        .height(Length::Fixed(6.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(bg_composer)),
                            border: Border {
                                radius: 3.0.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        });
                    let bucket_label: &str =
                        crate::i18n::localize_usage_bucket(loc, &b.label);
                    usage_col = usage_col.push(
                        column![
                            row![
                                text(bucket_label)
                                    .size(12.5)
                                    .font(font_medium())
                                    .color(text_primary),
                                space::horizontal(),
                                text(match loc {
                                    Locale::Ko => crate::i18n::ko_fmt1("pct_used_short", &pct.to_string()),
                                    Locale::En => format!("{pct}% used"),
                                    Locale::Ja => format!("{pct}% 使用"),
                                    Locale::Zh => format!("已使用 {pct}%"),
                                    Locale::Ru => format!("Использовано {pct}%"),
                                })
                                    .size(11.5)
                                    .color(text_secondary),
                            ]
                            .align_y(Alignment::Center),
                            bar_track,
                            text(reset_label).size(11).color(text_muted),
                        ]
                        .spacing(4),
                    );
                }
            }
            if !u.notice_text.is_empty() {
                usage_col = usage_col.push(
                    text(&u.notice_text)
                        .size(11.5)
                        .color(text_muted)
                        .wrapping(text::Wrapping::WordOrGlyph),
                );
            }
        } else if self.usage_loading {
            usage_col = usage_col.push(crate::loading::usage_card_compact(pal, self.loading_phase));
        } else {
            usage_col = usage_col.push(
                text(t(loc, "Unable to load usage limits."))
                    .size(12)
                    .color(text_muted),
            );
        }

        if let Some(q) = &self.quota_info {
            let has_items = !q.quotas.is_empty() || !q.best_bard_mode_for_next_turn.is_empty();
            if has_items {
                let mut q_header = row![
                    text(t(loc, "Live quota"))
                        .size(12)
                        .font(font_semibold())
                        .color(text_strong),
                    space::horizontal(),
                ]
                .spacing(8)
                .align_y(Alignment::Center);
                if !q.best_bard_mode_for_next_turn.is_empty() {
                    q_header = q_header.push(
                        container(
                            text(format!(
                                "{}: {}",
                                t(loc, "Recommended mode"),
                                q.best_bard_mode_for_next_turn
                            ))
                            .size(10.5)
                            .font(font_medium())
                            .color(accent),
                        )
                        .padding([2, 8])
                        .style(move |_| container::Style {
                            background: Some(Background::Color(accent_soft)),
                            border: Border {
                                radius: 8.0.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        }),
                    );
                }
                usage_col = usage_col.push(
                    container(space::horizontal())
                        .width(Fill)
                        .height(Length::Fixed(1.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(border_subtle)),
                            ..container::Style::default()
                        }),
                );
                usage_col = usage_col.push(q_header);

                for (qi_idx, item) in q.quotas.iter().enumerate() {
                    let rem_ratio = if item.max_quota > 0.0 {
                        (item.available_quota / item.max_quota).clamp(0.0, 1.0)
                    } else {
                        (1.0 - (item.percentage.clamp(0, 100) as f32 / 100.0)).clamp(0.0, 1.0)
                    };
                    let rem_pct = (rem_ratio * 100.0).round() as i32;
                    let fill_portion = ((rem_ratio * 100.0).round() as u16)
                        .max(if rem_ratio > 0.0 { 2 } else { 0 });
                    let empty_portion = 100u16.saturating_sub(fill_portion);
                    let bar_color = if rem_ratio <= 0.15 { danger } else { success };

                    let mut bar_row = row![].width(Fill).height(Length::Fixed(6.0));
                    if fill_portion > 0 {
                        bar_row = bar_row.push(
                            container(space::horizontal())
                                .width(Length::FillPortion(fill_portion))
                                .height(Fill)
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(bar_color)),
                                    border: Border {
                                        radius: 3.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                        );
                    }
                    if empty_portion > 0 {
                        bar_row = bar_row.push(
                            container(space::horizontal())
                                .width(Length::FillPortion(empty_portion))
                                .height(Fill),
                        );
                    }
                    let bar_track = container(bar_row)
                        .width(Fill)
                        .height(Length::Fixed(6.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(bg_composer)),
                            border: Border {
                                radius: 3.0.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        });

                    let title_label = if !item.subtitle_text.is_empty() {
                        item.subtitle_text.clone()
                    } else if q.quotas.len() == 1 {
                        t(loc, "Remaining").to_string()
                    } else {
                        format!("{} #{}", t(loc, "Remaining"), qi_idx + 1)
                    };
                    let value_label = if item.max_quota > 0.0 {
                        format!(
                            "{:.0} / {:.0} ({rem_pct}%)",
                            item.available_quota.max(0.0),
                            item.max_quota
                        )
                    } else {
                        format!("{rem_pct}%")
                    };
                    let mut item_col = column![
                        row![
                            text(title_label)
                                .size(12)
                                .font(font_medium())
                                .color(text_primary),
                            space::horizontal(),
                            text(value_label).size(11.5).color(text_secondary),
                        ]
                        .align_y(Alignment::Center),
                        bar_track,
                    ]
                    .spacing(4);
                    if item.next_refill_at_unix > 0 {
                        item_col = item_col.push(
                            text(format_reset_time(item.next_refill_at_unix, loc))
                                .size(11)
                                .color(text_muted),
                        );
                    }
                    if !item.banner_text.is_empty() {
                        item_col = item_col.push(
                            text(&item.banner_text)
                                .size(11)
                                .color(text_secondary)
                                .wrapping(text::Wrapping::WordOrGlyph),
                        );
                    }
                    usage_col = usage_col.push(item_col);
                }
            }
        }

        let usage_card = container(usage_col)
            .padding(14)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_chip)),
                border: Border {
                    radius: 14.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            });

        usage_card.into()
    }
}
