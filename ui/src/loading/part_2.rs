#![allow(unused_imports)]
use super::*;

use crate::theme::{AppTheme, font_medium, mix};
use crate::{Message, card_style};
use iced::gradient::Linear;
use iced::widget::{column, container, row, space, stack, text};
use iced::{Alignment, Background, Border, Color, Element, Fill, Gradient, Length, Radians};

/// Duration of one shimmer cycle in seconds. Relaxed but visibly active.
/// Group card skeleton for scheduled tasks (active / suggested).
pub(crate) fn schedules_list(
    pal: &AppTheme,
    phase: f32,
    rows: usize,
    base_stagger: f32,
) -> Element<'static, Message> {
    let bg_composer = pal.bg_composer;
    let border_subtle = pal.border_subtle;

    let mut rows_col = column![].spacing(0);
    for i in 0..rows {
        if i > 0 {
            rows_col = rows_col.push(thin_divider(border_subtle));
        }
        let st = base_stagger + i as f32 * 0.06;
        let title_w = 170.0 + ((i * 47) % 90) as f32;
        let desc_w = 240.0 + ((i * 59) % 120) as f32;
        rows_col = rows_col.push(
            container(
                row![
                    column![
                        bar(pal, phase, st, Length::Fixed(title_w), 13.5, 4.0),
                        bar(pal, phase, st + 0.03, Length::Fixed(desc_w), 11.0, 4.0),
                    ]
                    .spacing(7)
                    .width(Fill),
                    bar(pal, phase, st + 0.05, Length::Fixed(72.0), 26.0, 10.0),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([15, 18])
            .width(Fill),
        );
    }

    container(rows_col)
        .width(Fill)
        .style(move |_| group_card_style(bg_composer, border_subtle))
        .into()
}
/// 3-column large card grid skeleton for Notebooks (6 cards).
pub(crate) fn notebooks_grid(pal: &AppTheme, phase: f32) -> Element<'static, Message> {
    let bg_composer = pal.bg_composer;
    let border_subtle = pal.border_subtle;

    let mut grid = column![].spacing(14);
    for r_idx in 0..2 {
        let mut r = row![].spacing(14).width(Fill);
        for c_idx in 0..3 {
            let i = r_idx * 3 + c_idx;
            let st = i as f32 * 0.055;
            let title_w = 110.0 + ((i * 31) % 60) as f32;
            let card = container(
                column![
                    row![
                        bar(pal, phase, st, Length::Fixed(38.0), 38.0, 12.0),
                        space::horizontal(),
                        bar(pal, phase, st + 0.02, Length::Fixed(42.0), 18.0, 8.0),
                    ]
                    .align_y(Alignment::Center),
                    space::vertical(),
                    bar(pal, phase, st + 0.04, Length::Fixed(title_w), 14.0, 4.0),
                    bar(pal, phase, st + 0.06, Length::Fixed(74.0), 11.0, 4.0),
                ]
                .spacing(7)
                .height(Fill),
            )
            .padding(18)
            .width(Fill)
            .height(Length::Fixed(146.0))
            .style(move |_| group_card_style(bg_composer, border_subtle));
            r = r.push(card);
        }
        grid = grid.push(r);
    }
    grid.into()
}
/// 2-column card grid skeleton for the Gems hub (6 cards).
pub(crate) fn gems_grid(pal: &AppTheme, phase: f32) -> Element<'static, Message> {
    let bg_composer = pal.bg_composer;
    let border_subtle = pal.border_subtle;

    let mut grid = column![].spacing(12);
    for r_idx in 0..3 {
        let mut r = row![].spacing(12).width(Fill);
        for c_idx in 0..2 {
            let i = r_idx * 2 + c_idx;
            let st = i as f32 * 0.055;
            let title_w = 120.0 + ((i * 37) % 70) as f32;
            let card = container(
                column![
                    row![
                        bar(pal, phase, st, Length::Fixed(34.0), 34.0, 10.0),
                        space::horizontal(),
                        bar(pal, phase, st + 0.02, Length::Fixed(64.0), 18.0, 9.0),
                    ]
                    .align_y(Alignment::Center),
                    bar(pal, phase, st + 0.03, Length::Fixed(title_w), 14.5, 4.0),
                    frac_bar(pal, phase, st + 0.05, 10, 10, 11.5, 4.0),
                    frac_bar(pal, phase, st + 0.07, 7, 10, 11.5, 4.0),
                ]
                .spacing(9),
            )
            .padding(16)
            .width(Fill)
            .style(move |_| card_style(bg_composer, border_subtle));
            r = r.push(card);
        }
        grid = grid.push(r);
    }
    grid.into()
}
/// Loading skeleton for an individual Gem landing page.
pub(crate) fn gem_landing(pal: &AppTheme, phase: f32) -> Element<'static, Message> {
    let bg_composer = pal.bg_composer;
    let border_subtle = pal.border_subtle;

    let header = column![
        row![
            circle(pal, phase, 0.0, 26.0),
            bar(pal, phase, 0.02, Length::Fixed(180.0), 22.0, 6.0),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        frac_bar(pal, phase, 0.05, 8, 10, 13.0, 4.0),
    ]
    .spacing(10);

    let mut starters = column![].spacing(10);
    for (i, num) in [9u16, 7, 8].iter().enumerate() {
        let st = 0.09 + i as f32 * 0.05;
        starters = starters.push(
            container(frac_bar(pal, phase, st, *num, 10, 13.0, 4.0))
                .padding([15, 18])
                .width(Fill)
                .style(move |_| card_style(bg_composer, border_subtle)),
        );
    }

    column![header, starters].spacing(20).width(Fill).into()
}
/// Inner skeleton for the usage limits page group card (2 buckets).
pub(crate) fn usage_limits(pal: &AppTheme, phase: f32) -> Element<'static, Message> {
    let border_subtle = pal.border_subtle;
    let mut rows_col = column![].spacing(0);
    for (i, label_w) in [112.0, 136.0].iter().enumerate() {
        if i > 0 {
            rows_col = rows_col.push(thin_divider(border_subtle));
        }
        let st = i as f32 * 0.09;
        rows_col = rows_col.push(
            container(
                column![
                    row![
                        bar(pal, phase, st, Length::Fixed(*label_w), 14.0, 4.0),
                        space::horizontal(),
                        bar(pal, phase, st + 0.03, Length::Fixed(64.0), 13.0, 4.0),
                    ]
                    .align_y(Alignment::Center),
                    bar(pal, phase, st + 0.05, Fill, 8.0, 4.0),
                    bar(pal, phase, st + 0.08, Length::Fixed(164.0), 11.5, 4.0),
                ]
                .spacing(10),
            )
            .padding([18, 20])
            .width(Fill),
        );
    }
    rows_col.into()
}
/// Compact inner skeleton for the settings modal usage card (2 buckets).
pub(crate) fn usage_card_compact(pal: &AppTheme, phase: f32) -> Element<'static, Message> {
    let mut col = column![].spacing(10);
    for (i, label_w) in [92.0, 114.0].iter().enumerate() {
        let st = i as f32 * 0.09;
        col = col.push(
            column![
                row![
                    bar(pal, phase, st, Length::Fixed(*label_w), 12.0, 4.0),
                    space::horizontal(),
                    bar(pal, phase, st + 0.03, Length::Fixed(52.0), 11.0, 4.0),
                ]
                .align_y(Alignment::Center),
                bar(pal, phase, st + 0.05, Fill, 6.0, 3.0),
                bar(pal, phase, st + 0.08, Length::Fixed(130.0), 10.0, 4.0),
            ]
            .spacing(6),
        );
    }
    col.into()
}
/// Server skills list skeleton (shared by settings modal and customization skills tab, 3 rows).
pub(crate) fn skills_list(pal: &AppTheme, phase: f32) -> Element<'static, Message> {
    let bg_composer = pal.bg_composer;
    let border_subtle = pal.border_subtle;

    let mut col = column![].spacing(8);
    for (i, (title_w, desc_num)) in [(140.0, 8u16), (175.0, 9), (125.0, 7)].iter().enumerate() {
        let st = i as f32 * 0.07;
        col = col.push(
            container(
                row![
                    column![
                        bar(pal, phase, st, Length::Fixed(*title_w), 13.0, 4.0),
                        frac_bar(pal, phase, st + 0.03, *desc_num, 10, 11.0, 4.0),
                    ]
                    .spacing(6)
                    .width(Fill),
                    bar(pal, phase, st + 0.05, Length::Fixed(44.0), 22.0, 11.0),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([10, 12])
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_composer)),
                border: Border {
                    radius: 11.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..container::Style::default()
            }),
        );
    }
    col.into()
}
/// Skeleton for server full-text search results in the search modal (3 rows).
pub(crate) fn search_hits(pal: &AppTheme, phase: f32) -> Element<'static, Message> {
    let mut col = column![].spacing(6);
    for (i, (title_w, snip_num)) in [(180.0, 9u16), (220.0, 7), (155.0, 8)].iter().enumerate() {
        let st = i as f32 * 0.07;
        col = col.push(
            container(
                column![
                    bar(pal, phase, st, Length::Fixed(*title_w), 13.0, 4.0),
                    frac_bar(pal, phase, st + 0.03, *snip_num, 10, 11.0, 4.0),
                ]
                .spacing(6),
            )
            .padding([9, 12])
            .width(Fill),
        );
    }
    col.into()
}
#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn lum(c: Color) -> f32 {
        0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
    }

    #[test]
    pub(super) fn shimmer_palette_has_sufficient_contrast_in_light_and_dark_modes() {
        for is_dark in [false, true] {
            let pal = AppTheme::fallback(is_dark);
            let (base, hi) = shimmer_palette(&pal);
            let diff_base_hi = (lum(hi) - lum(base)).abs();
            assert!(
                diff_base_hi >= 0.06,
                "is_dark={is_dark}: luminance contrast between base and hi ({diff_base_hi:.3}) should be sufficient"
            );
            // In light mode, base must stand out against cards (#fff),
            // and in dark mode, base must stand out visibly brighter than the canvas (#131314).
            let surface = if is_dark { pal.bg_canvas } else { pal.bg_composer };
            let diff_surface = (lum(base) - lum(surface)).abs();
            assert!(
                diff_surface >= 0.05,
                "is_dark={is_dark}: luminance contrast between surface and base ({diff_surface:.3}) should be sufficient"
            );
        }
    }

    #[test]
    pub(super) fn all_skeletons_and_spinners_build_without_panic_across_modes_and_phases() {
        for is_dark in [false, true] {
            let pal = AppTheme::fallback(is_dark);
            for phase in [0.0, STATIC_PHASE, 0.75, 1.0, -0.25] {
                let _ = top_bar(&pal, phase);
                let _ = spinner(&pal, phase, 5.0);
                let _ = spinner_colored(&pal, pal.accent_fg, phase, 4.5);
                let _ = inline(&pal, phase, "Loading...", 13.0, pal.text_secondary);
                let _ = inline_button(&pal, phase, "Processing...", 12.5, pal.accent);
                let _ = centered_spinner(&pal, phase, "Loading conversation history...");
                let _ = sidebar_conversations(&pal, phase);
                let _ = library(&pal, phase);
                let _ = image_tile(&pal, phase, 0.1, 164.0, 12.0);
                let _ = markdown_image(&pal, phase, "Loading image...");
                let _ = schedules_list(&pal, phase, 3, 0.0);
                let _ = notebooks_grid(&pal, phase);
                let _ = gems_grid(&pal, phase);
                let _ = gem_landing(&pal, phase);
                let _ = usage_limits(&pal, phase);
                let _ = usage_card_compact(&pal, phase);
                let _ = skills_list(&pal, phase);
                let _ = search_hits(&pal, phase);
            }
        }
    }
}
