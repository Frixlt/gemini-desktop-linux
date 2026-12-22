#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    /// Dedicated usage limits page (1:1 with official app — `Settings -> Usage limits`).
    pub(crate) fn view_usage_limits(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let accent = pal.accent;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;

        let tier_badge = if !self.profile.tier.is_empty() {
            self.profile.tier.to_uppercase()
        } else {
            "GEMINI".into()
        };

        let header = column![
            row![
                text(t(loc, "Usage limits"))
                    .size(28)
                    .font(font_semibold())
                    .color(text_strong),
                container(
                    text(tier_badge)
                        .size(11.5)
                        .font(font_semibold())
                        .color(text_secondary),
                )
                .padding([4, 10])
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg_chip)),
                    border: Border {
                        radius: 8.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }),
                space::horizontal(),
                button(
                    row![
                        Icon::Refresh.view(14.0, text_secondary),
                        text(t(loc, "Refresh")).size(12.5).color(text_secondary),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::SwitchSection(ActiveSection::UsageLimits))
                .padding([6, 12])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 12.0)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(t(loc, "Your plan determines how much you can use Gemini. Advanced models and features may use more of your limit."))
            .size(13)
            .color(text_secondary),
            text(t(loc, "Just updated")).size(12).color(text_muted),
        ]
        .spacing(8);

        let meter_bar = |pct: i32| -> Element<'_, Message> {
            let clamped = pct.clamp(0, 100) as u16;
            let fill_p = clamped.max(if pct > 0 { 2 } else { 0 });
            let rem_p = 100u16.saturating_sub(fill_p);
            let mut bar = row![].width(Fill).height(Length::Fixed(8.0));
            if fill_p > 0 {
                bar = bar.push(
                    container(space::horizontal())
                        .width(Length::FillPortion(fill_p))
                        .height(Fill)
                        .style(move |_| container::Style {
                            background: Some(Background::Color(accent)),
                            border: Border {
                                radius: 4.0.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        }),
                );
            }
            if rem_p > 0 {
                bar = bar.push(space::horizontal().width(Length::FillPortion(rem_p)));
            }
            container(bar)
                .width(Fill)
                .height(Length::Fixed(8.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg_chip)),
                    border: Border {
                        radius: 4.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                })
                .into()
        };

        let mut rows_col = column![].spacing(0);
        if let Some(u) = &self.usage_info {
            if u.buckets.is_empty() {
                rows_col = rows_col.push(
                    container(
                        text(t(loc, "No usage limit buckets to display."))
                            .size(13)
                            .color(text_secondary),
                    )
                    .padding(20)
                    .width(Fill),
                );
            } else {
                for (b_idx, b) in u.buckets.iter().enumerate() {
                    if b_idx > 0 {
                        rows_col = rows_col.push(thin_divider(border_subtle));
                    }
                    let pct = (b.used_ratio.clamp(0.0, 1.0) * 100.0).round() as i32;
                    let used_txt = match loc {
                        Locale::Ko => crate::i18n::ko_fmt1("pct_used", &pct.to_string()),
                        Locale::En => format!("{pct}% used"),
                        Locale::Ja => format!("{pct}% 使用済み"),
                        Locale::Zh => format!("已使用 {pct}%"),
                        Locale::Ru => format!("Использовано {pct}%"),
                    };
                    let bucket_label: &str =
                        crate::i18n::localize_usage_bucket(loc, &b.label);
                    let reset_txt = format_usage_reset_secs(b.reset_at_unix, loc);

                    rows_col = rows_col.push(
                        container(
                            column![
                                row![
                                    text(bucket_label)
                                        .size(15)
                                        .font(font_semibold())
                                        .color(text_strong),
                                    space::horizontal(),
                                    text(used_txt)
                                        .size(13.5)
                                        .font(font_medium())
                                        .color(text_primary),
                                ]
                                .align_y(Alignment::Center),
                                meter_bar(pct),
                                text(reset_txt).size(12.5).color(text_secondary),
                            ]
                            .spacing(10),
                        )
                        .padding([18, 20])
                        .width(Fill),
                    );
                }
            }
        } else if self.usage_loading {
            rows_col = rows_col.push(crate::loading::usage_limits(pal, self.loading_phase));
        } else {
            rows_col = rows_col.push(
                container(
                    text(t(loc, "Unable to load usage limits."))
                        .size(13.5)
                        .color(text_secondary),
                )
                .padding(22)
                .width(Fill),
            );
        }

        if let Some(q) = &self.quota_info
            && !q.quotas.is_empty()
        {
            for item in &q.quotas {
                let rem_ratio = if item.max_quota > 0.0 {
                    (item.available_quota / item.max_quota).clamp(0.0, 1.0)
                } else {
                    (1.0 - (item.percentage.clamp(0, 100) as f32 / 100.0)).clamp(0.0, 1.0)
                };
                let pct = (rem_ratio * 100.0).round() as i32;
                let detail = if item.max_quota > 0.0 {
                    format!(
                        "{:.0} / {:.0} ({}%)",
                        item.available_quota, item.max_quota, pct
                    )
                } else {
                    format!("{pct}%")
                };
                rows_col = rows_col.push(thin_divider(border_subtle)).push(
                    container(
                        column![
                            row![
                                text(t(loc, "Live quota"))
                                    .size(15)
                                    .font(font_semibold())
                                    .color(text_strong),
                                space::horizontal(),
                                text(detail).size(13).color(text_secondary),
                            ]
                            .align_y(Alignment::Center),
                            meter_bar(pct),
                        ]
                        .spacing(10),
                    )
                    .padding([18, 20])
                    .width(Fill),
                );
            }
        }

        let card = container(rows_col)
            .width(Fill)
            .style(move |_| group_card_style(bg_composer, border_subtle));

        self.wrap_section_page(column![header, card].spacing(20))
    }

}

pub(crate) fn format_usage_reset_secs(reset_at_unix: i64, locale: Locale) -> String {
    if reset_at_unix <= 0 {
        return String::new();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let diff = reset_at_unix - now;
    if diff <= 0 {
        return t(locale, "Resets soon").to_string();
    }
    let days = diff / 86_400;
    let hours = (diff % 86_400) / 3_600;
    let mins = (diff % 3_600) / 60;
    match locale {
        Locale::Ko => {
            if days > 0 {
                crate::i18n::ko_fmt2("reset_dh", &days.to_string(), &hours.to_string())
            } else if hours > 0 {
                crate::i18n::ko_fmt2("reset_hm", &hours.to_string(), &mins.to_string())
            } else {
                crate::i18n::ko_fmt1("reset_m", &mins.to_string())
            }
        }
        Locale::En => {
            if days > 0 {
                format!("Resets in about {days}d {hours}h")
            } else if hours > 0 {
                format!("Resets in about {hours}h {mins}m")
            } else {
                format!("Resets in about {mins}m")
            }
        }
        Locale::Ja => {
            if days > 0 {
                format!("約 {days}日 {hours}時間後にリセット")
            } else if hours > 0 {
                format!("約 {hours}時間 {mins}分後にリセット")
            } else {
                format!("約 {mins}分後にリセット")
            }
        }
        Locale::Zh => {
            if days > 0 {
                format!("约 {days} 天 {hours} 小时后重置")
            } else if hours > 0 {
                format!("约 {hours} 小时 {mins} 分钟后重置")
            } else {
                format!("约 {mins} 分钟后重置")
            }
        }
        Locale::Ru => {
            if days > 0 {
                format!("Сброс примерно через {days} дн. {hours} ч")
            } else if hours > 0 {
                format!("Сброс примерно через {hours} ч {mins} мин")
            } else {
                format!("Сброс примерно через {mins} мин")
            }
        }
    }
}

