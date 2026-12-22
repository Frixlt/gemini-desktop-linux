#![allow(unused_imports)]
use super::*;

#[derive(Debug, Clone, Default)]
pub(super) struct UsageRingSummary {
    pub(super) has_data: bool,
    pub(super) five_hour_remaining: f32,
    pub(super) five_hour_exhausted: bool,
    pub(super) five_hour_reset_at_unix: i64,
    pub(super) weekly_remaining: f32,
    pub(super) weekly_exhausted: bool,
    pub(super) weekly_reset_at_unix: i64,
}


use iced::widget::column;

pub(super) fn is_weekly_bucket(b: &UsageBucket) -> bool {
    let l = b.label.trim().to_lowercase();
    crate::i18n::is_weekly_bucket_label(&l)
}

pub(super) fn extract_usage_ring_summary(usage: Option<&UsageInfo>) -> UsageRingSummary {
    let Some(u) = usage else {
        return UsageRingSummary::default();
    };
    if u.buckets.is_empty() {
        return UsageRingSummary::default();
    }

    let weekly_bucket = u
        .buckets
        .iter()
        .find(|b| is_weekly_bucket(b))
        .or_else(|| u.buckets.get(1));

    let five_hour_bucket = u
        .buckets
        .iter()
        .find(|b| !is_weekly_bucket(b))
        .or_else(|| u.buckets.first());

    let (five_rem, five_exh, five_reset) = if let Some(b) = five_hour_bucket {
        let used = b.used_ratio.clamp(0.0, 1.0);
        let rem = (1.0 - used).clamp(0.0, 1.0);
        (rem, used >= 0.995 || rem <= 0.005, b.reset_at_unix)
    } else {
        (1.0, false, 0)
    };

    let (week_rem, week_exh, week_reset) = if let Some(b) = weekly_bucket {
        let used = b.used_ratio.clamp(0.0, 1.0);
        let rem = (1.0 - used).clamp(0.0, 1.0);
        (rem, used >= 0.995 || rem <= 0.005, b.reset_at_unix)
    } else {
        (1.0, false, 0)
    };

    UsageRingSummary {
        has_data: true,
        five_hour_remaining: five_rem,
        five_hour_exhausted: five_exh,
        five_hour_reset_at_unix: five_reset,
        weekly_remaining: week_rem,
        weekly_exhausted: week_exh,
        weekly_reset_at_unix: week_reset,
    }
}

impl App {
    pub(super) fn usage_ring_palette(&self, summary: &UsageRingSummary) -> (Color, Color) {
        let pal = &self.palette;
        let is_dark = pal.is_dark;
        let min_rem = summary.five_hour_remaining.min(summary.weekly_remaining);
        let fill_color = if summary.five_hour_exhausted || summary.weekly_exhausted {
            pal.danger
        } else if min_rem <= 0.25 {
            if is_dark {
                Color::from_rgb(1.0, 0.78, 0.22)
            } else {
                Color::from_rgb(0.85, 0.52, 0.05)
            }
        } else if is_dark {
            Color::from_rgb(0.35, 0.78, 1.0)
        } else {
            Color::from_rgb(0.11, 0.45, 0.92)
        };
        let track_color = if is_dark {
            Color::from_rgba(1.0, 1.0, 1.0, 0.14)
        } else {
            Color::from_rgba(0.0, 0.0, 0.0, 0.13)
        };
        (fill_color, track_color)
    }

    pub(super) fn build_usage_ring_tooltip_body(&self, summary: &UsageRingSummary) -> Element<'_, Message> {
        let pal = &self.palette;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let danger = pal.danger;
        let loc = self.locale;

        if summary.has_data {
            let five_pct = (summary.five_hour_remaining * 100.0).round() as i32;
            let week_pct = (summary.weekly_remaining * 100.0).round() as i32;

            let (five_title, week_title, exhausted_lbl) = match loc {
                Locale::Ru => ("5ч лимит", "Недельный лимит", "Исчерпан"),
                Locale::En => ("5h limit", "Weekly limit", "Exhausted"),
                Locale::Ko => crate::i18n::ko_usage_ring_labels(),
                Locale::Ja => ("5時間上限", "週間上限", "上限到達"),
                Locale::Zh => ("5小时限额", "每周限额", "已用尽"),
            };

            let fmt_rem = |pct: i32, exhausted: bool| -> String {
                if exhausted {
                    exhausted_lbl.to_string()
                } else {
                    match loc {
                        Locale::Ru => format!("Осталось {pct}%"),
                        Locale::En => format!("{pct}% left"),
                        Locale::Ko => crate::i18n::ko_fmt1("pct_left", &pct.to_string()),
                        Locale::Ja => format!("残り {pct}%"),
                        Locale::Zh => format!("剩余 {pct}%"),
                    }
                }
            };

            let five_reset = format_usage_reset_secs(summary.five_hour_reset_at_unix, loc);
            let week_reset = format_usage_reset_secs(summary.weekly_reset_at_unix, loc);

            let mut tip_col = column![
                row![
                    text(five_title)
                        .size(11.5)
                        .font(font_semibold())
                        .color(text_strong),
                    space::horizontal().width(Length::Fixed(10.0)),
                    text(fmt_rem(five_pct, summary.five_hour_exhausted))
                        .size(11.5)
                        .font(font_medium())
                        .color(if summary.five_hour_exhausted {
                            danger
                        } else {
                            text_primary
                        }),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(3);
            if !five_reset.is_empty() {
                tip_col = tip_col.push(text(five_reset).size(10.5).color(text_secondary));
            }
            tip_col = tip_col.push(space::vertical().height(Length::Fixed(4.0)));
            tip_col = tip_col.push(
                row![
                    text(week_title)
                        .size(11.5)
                        .font(font_semibold())
                        .color(text_strong),
                    space::horizontal().width(Length::Fixed(10.0)),
                    text(fmt_rem(week_pct, summary.weekly_exhausted))
                        .size(11.5)
                        .font(font_medium())
                        .color(if summary.weekly_exhausted {
                            danger
                        } else {
                            text_primary
                        }),
                ]
                .align_y(Alignment::Center),
            );
            if !week_reset.is_empty() {
                tip_col = tip_col.push(text(week_reset).size(10.5).color(text_secondary));
            }
            tip_col = tip_col.push(space::vertical().height(Length::Fixed(4.0)));
            let hint_lbl = match loc {
                Locale::Ru => "ПКМ — обновить лимиты",
                _ => "Right-click to refresh",
            };
            tip_col = tip_col.push(text(hint_lbl).size(10.0).color(text_secondary));
            tip_col.into()
        } else {
            let loading_lbl = match loc {
                Locale::Ru => "Лимиты использования",
                Locale::En => "Usage limits",
                Locale::Ko => "Usage limits",
                Locale::Ja => "使用量上限",
                Locale::Zh => "使用限额",
            };
            text(loading_lbl).size(11.5).color(text_primary).into()
        }
    }

    pub(super) fn view_usage_limits_ring_button(&self, usage_open: bool) -> Element<'_, Message> {
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let danger = pal.danger;

        let summary = extract_usage_ring_summary(self.usage_info.as_ref());
        let (fill_color, track_color) = self.usage_ring_palette(&summary);

        let ring_canvas = canvas(UsageLimitsRing {
            cache: &self.usage_ring_cache,
            five_hour_remaining: summary.five_hour_remaining,
            five_hour_exhausted: summary.five_hour_exhausted,
            weekly_remaining: summary.weekly_remaining,
            weekly_exhausted: summary.weekly_exhausted,
            has_data: summary.has_data,
            fill_color,
            track_color,
            danger_color: danger,
        })
        .width(Length::Fixed(24.0))
        .height(Length::Fixed(24.0));

        let ring_btn = button(container(ring_canvas).center(Fill))
            .on_press(Message::SwitchSection(ActiveSection::UsageLimits))
            .padding(0)
            .width(Length::Fixed(34.0))
            .height(Length::Fixed(34.0))
            .style(move |_, status| {
                if usage_open {
                    button::Style {
                        background: Some(Background::Color(bg_hover)),
                        text_color: text_strong,
                        border: Border {
                            radius: 17.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                } else {
                    ghost_btn_style(status, bg_hover, text_primary, 17.0)
                }
            });

        let ring_area = iced::widget::mouse_area(ring_btn)
            .on_right_press(Message::RefreshUsageLimits);

        let tip_body = self.build_usage_ring_tooltip_body(&summary);

        tooltip(
            ring_area,
            container(tip_body).padding([8, 11]).style(move |_| {
                container::Style {
                    background: Some(Background::Color(bg_composer)),
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    ..container::Style::default()
                }
            }),
            tooltip::Position::Top,
        )
        .gap(6.0)
        .into()
    }

    /// Compact high-contrast usage limits pill shown in the bottom-left corner when the sidebar is collapsed.
    pub(crate) fn view_collapsed_usage_badge(&self) -> Element<'_, Message> {
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let danger = pal.danger;
        let loc = self.locale;

        let summary = extract_usage_ring_summary(self.usage_info.as_ref());
        let (fill_color, track_color) = self.usage_ring_palette(&summary);

        let ring_canvas = canvas(UsageLimitsRing {
            cache: &self.usage_ring_cache,
            five_hour_remaining: summary.five_hour_remaining,
            five_hour_exhausted: summary.five_hour_exhausted,
            weekly_remaining: summary.weekly_remaining,
            weekly_exhausted: summary.weekly_exhausted,
            has_data: summary.has_data,
            fill_color,
            track_color,
            danger_color: danger,
        })
        .width(Length::Fixed(20.0))
        .height(Length::Fixed(20.0));

        let compact_label = if summary.has_data {
            let five_pct = (summary.five_hour_remaining * 100.0).round() as i32;
            let week_pct = (summary.weekly_remaining * 100.0).round() as i32;
            match loc {
                Locale::Ru => format!("5ч {five_pct}% · Нед {week_pct}%"),
                _ => format!("5h {five_pct}% · W {week_pct}%"),
            }
        } else {
            "…".to_string()
        };

        let badge_btn = button(
            row![
                ring_canvas,
                text(compact_label)
                    .size(11.5)
                    .font(font_medium())
                    .color(text_primary),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .on_press(Message::SwitchSection(ActiveSection::UsageLimits))
        .padding([6, 11])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if hovered { bg_hover } else { bg_composer })),
                text_color: text_primary,
                border: Border {
                    radius: 16.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..button::Style::default()
            }
        });

        let badge_area = iced::widget::mouse_area(badge_btn)
            .on_right_press(Message::RefreshUsageLimits);

        let tip_body = self.build_usage_ring_tooltip_body(&summary);

        tooltip(
            badge_area,
            container(tip_body).padding([8, 11]).style(move |_| {
                container::Style {
                    background: Some(Background::Color(bg_composer)),
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    ..container::Style::default()
                }
            }),
            tooltip::Position::Top,
        )
        .gap(6.0)
        .into()
    }
}

