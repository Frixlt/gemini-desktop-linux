#![allow(unused_imports)]
//! Loading UI: shape-matched shimmer/pulse skeletons and a 3-dot mini spinner for compact areas.
//! Animation phase (`App::loading_phase`) is updated via `window::frames()` only while a loading
//! widget is visible, keeping idle resource usage at zero.

use crate::theme::{AppTheme, font_medium, mix};
use crate::{Message, card_style};
use iced::gradient::Linear;
use iced::widget::{column, container, row, space, stack, text};
use iced::{Alignment, Background, Border, Color, Element, Fill, Gradient, Length, Radians};

/// Duration of one shimmer cycle in seconds. Relaxed but visibly active.
mod part_2;
#[allow(unused_imports)]
pub use part_2::*;

pub(crate) const CYCLE_SECS: f32 = 1.45;
/// Default static phase for tests or first frames (light sweep passing near the center).
pub(crate) const STATIC_PHASE: f32 = 0.38;
/// Computes skeleton base color and shimmer highlight color from the current theme (light, dark, or Omarchy).
pub(crate) fn shimmer_palette(pal: &AppTheme) -> (Color, Color) {
    if pal.is_dark {
        let base = mix(pal.bg_canvas, pal.text_primary, 0.11);
        let hi = mix(pal.bg_canvas, pal.text_primary, 0.22);
        (base, hi)
    } else {
        let base = mix(pal.bg_canvas, pal.text_primary, 0.085);
        let hi = mix(pal.bg_canvas, Color::WHITE, 0.78);
        (base, hi)
    }
}
/// Slightly tilted horizontal linear-gradient shimmer plus subtle brightness pulse.
pub(crate) fn shimmer_bg(pal: &AppTheme, phase: f32, stagger: f32) -> Background {
    let (base, hi) = shimmer_palette(pal);
    let p = (phase - stagger).rem_euclid(1.0);
    // Subtle global pulse gives the skeleton a gentle breathing feel.
    let pulse = 0.5 + 0.5 * (p * std::f32::consts::TAU).sin();
    let base_pulsed = mix(base, hi, pulse * 0.14);

    // Sweep the highlight center smoothly from -0.35 to 1.35
    let center = -0.35 + p * 1.70;
    let half_w = 0.30;

    let sample = |pos: f32| -> Color {
        let d = ((pos - center).abs() / half_w).clamp(0.0, 1.0);
        // Cosine profile softens the sweep edges naturally
        let k = 0.5 * (1.0 + (d * std::f32::consts::PI).cos());
        mix(base_pulsed, hi, k)
    };

    let candidates = [
        0.0,
        center - half_w,
        center - half_w * 0.5,
        center,
        center + half_w * 0.5,
        center + half_w,
        1.0,
    ];
    let mut grad = Linear::new(Radians(std::f32::consts::FRAC_PI_2 - 0.18));
    let mut last: Option<f32> = None;
    for raw in candidates {
        if !(0.0..=1.0).contains(&raw) {
            continue;
        }
        if last.is_some_and(|prev| (raw - prev).abs() < 0.005) {
            continue;
        }
        grad = grad.add_stop(raw, sample(raw));
        last = Some(raw);
    }
    if last.is_none_or(|prev| (1.0 - prev).abs() >= 0.005) {
        grad = grad.add_stop(1.0, sample(1.0));
    }
    Background::Gradient(Gradient::Linear(grad))
}
/// Rectangular skeleton block (rounded bar).
pub(crate) fn bar(
    pal: &AppTheme,
    phase: f32,
    stagger: f32,
    width: Length,
    height: f32,
    radius: f32,
) -> Element<'static, Message> {
    let bg = shimmer_bg(pal, phase, stagger);
    container(space::horizontal())
        .width(width)
        .height(Length::Fixed(height))
        .style(move |_| container::Style {
            background: Some(bg),
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}
/// Skeleton bar spanning `num / den` of its parent width (for text lines).
pub(super) fn frac_bar(
    pal: &AppTheme,
    phase: f32,
    stagger: f32,
    num: u16,
    den: u16,
    height: f32,
    radius: f32,
) -> Element<'static, Message> {
    let rest = den.saturating_sub(num);
    if rest == 0 {
        return bar(pal, phase, stagger, Fill, height, radius);
    }
    row![
        bar(pal, phase, stagger, Length::FillPortion(num), height, radius),
        space::horizontal().width(Length::FillPortion(rest)),
    ]
    .width(Fill)
    .into()
}
/// Circular skeleton block (avatar/icon placeholder).
pub(super) fn circle(pal: &AppTheme, phase: f32, stagger: f32, size: f32) -> Element<'static, Message> {
    bar(pal, phase, stagger, Length::Fixed(size), size, size / 2.0)
}
pub(super) fn thin_divider(color: Color) -> Element<'static, Message> {
    container(space::horizontal())
        .width(Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            ..container::Style::default()
        })
        .into()
}
pub(super) fn group_card_style(bg: Color, border_col: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            radius: 18.0.into(),
            width: 1.0,
            color: border_col,
        },
        ..container::Style::default()
    }
}
/// 2px flowing indeterminate progress bar tucked directly beneath the header.
pub(crate) fn top_bar(pal: &AppTheme, phase: f32) -> Element<'static, Message> {
    let p = phase.rem_euclid(1.0);
    let center = -0.25 + p * 1.50;
    let half_w = 0.24;
    let track = if pal.is_dark {
        Color::from_rgba(1.0, 1.0, 1.0, 0.05)
    } else {
        Color::from_rgba(0.0, 0.0, 0.0, 0.04)
    };
    let mut accent = pal.accent;
    accent.a = if pal.is_dark { 0.88 } else { 0.78 };

    let sample = |pos: f32| -> Color {
        let d = ((pos - center).abs() / half_w).clamp(0.0, 1.0);
        let k = 0.5 * (1.0 + (d * std::f32::consts::PI).cos());
        mix(track, accent, k)
    };

    let candidates = [0.0, center - half_w, center, center + half_w, 1.0];
    let mut grad = Linear::new(Radians(std::f32::consts::FRAC_PI_2));
    let mut last: Option<f32> = None;
    for raw in candidates {
        if !(0.0..=1.0).contains(&raw) {
            continue;
        }
        if last.is_some_and(|prev| (raw - prev).abs() < 0.005) {
            continue;
        }
        grad = grad.add_stop(raw, sample(raw));
        last = Some(raw);
    }
    if last.is_none_or(|prev| (1.0 - prev).abs() >= 0.005) {
        grad = grad.add_stop(1.0, sample(1.0));
    }

    container(space::horizontal())
        .width(Fill)
        .height(Length::Fixed(2.0))
        .style(move |_| container::Style {
            background: Some(Background::Gradient(Gradient::Linear(grad))),
            ..container::Style::default()
        })
        .into()
}
/// 3-dot phase-shifted wave mini spinner (defaults to `pal.accent`).
pub(crate) fn spinner(pal: &AppTheme, phase: f32, dot_size: f32) -> Element<'static, Message> {
    spinner_colored(pal, pal.accent, phase, dot_size)
}
/// 3-dot wave mini spinner with configurable active dot color for contrast on buttons/badges.
pub(crate) fn spinner_colored(
    pal: &AppTheme,
    active: Color,
    phase: f32,
    dot_size: f32,
) -> Element<'static, Message> {
    let dim = if pal.is_dark {
        Color::from_rgba(active.r, active.g, active.b, 0.30)
    } else {
        Color::from_rgba(active.r, active.g, active.b, 0.26)
    };
    let mut r = row![]
        .spacing((dot_size * 0.72).max(3.0))
        .align_y(Alignment::Center);
    for i in 0..3 {
        let dp = (phase - i as f32 * 0.17).rem_euclid(1.0);
        // Lively waveform that swells smoothly during 0..0.55 and rests during 0.55..1.0
        let wave = if dp < 0.55 {
            (dp / 0.55 * std::f32::consts::PI).sin().powf(1.6)
        } else {
            0.0
        };
        let color = mix(dim, active, wave);
        let sz = dot_size * (0.80 + 0.28 * wave);
        let box_sz = dot_size * 1.12;
        let dot = container(
            container(space::horizontal())
                .width(Length::Fixed(sz))
                .height(Length::Fixed(sz))
                .style(move |_| container::Style {
                    background: Some(Background::Color(color)),
                    border: Border {
                        radius: (sz / 2.0).into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }),
        )
        .width(Length::Fixed(box_sz))
        .height(Length::Fixed(box_sz))
        .center(Length::Fixed(box_sz));
        r = r.push(dot);
    }
    r.into()
}
/// Mini spinner + text for compact areas (popovers, inline status, load-more, waiting states).
pub(crate) fn inline<'a>(
    pal: &AppTheme,
    phase: f32,
    label: &'a str,
    text_size: f32,
    text_color: Color,
) -> Element<'a, Message> {
    let dot_size = (text_size * 0.36).clamp(4.0, 5.5);
    row![
        spinner(pal, phase, dot_size),
        text(label).size(text_size).color(text_color),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}
/// Compact mini spinner + medium-weight text for buttons (configurable active color).
pub(crate) fn inline_button<'a>(
    pal: &AppTheme,
    phase: f32,
    label: &'a str,
    text_size: f32,
    color: Color,
) -> Element<'a, Message> {
    let dot_size = (text_size * 0.34).clamp(3.6, 5.0);
    row![
        spinner_colored(pal, color, phase, dot_size),
        text(label).size(text_size).font(font_medium()).color(color),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}
/// Centered mini spinner + message for screens with unknown content length, such as conversation history loading.
pub(crate) fn centered_spinner<'a>(
    pal: &AppTheme,
    phase: f32,
    label: &'a str,
) -> Element<'a, Message> {
    let text_secondary = pal.text_secondary;
    container(
        column![
            spinner(pal, phase, 7.5),
            text(label).size(13.5).color(text_secondary),
        ]
        .spacing(14)
        .align_x(Alignment::Center),
    )
    .width(Fill)
    .height(Fill)
    .center(Fill)
    .into()
}
/// Initial loading skeleton for the sidebar recent conversations list (7 rows).
pub(crate) fn sidebar_conversations(pal: &AppTheme, phase: f32) -> Element<'static, Message> {
    let ratios: &[(u16, u16)] = &[
        (9, 10),
        (7, 10),
        (8, 10),
        (6, 10),
        (9, 10),
        (7, 10),
        (5, 10),
    ];
    let mut col = column![].spacing(4).padding([4, 6]);
    for (i, (num, den)) in ratios.iter().enumerate() {
        let st = i as f32 * 0.055;
        col = col.push(
            container(frac_bar(pal, phase, st, *num, *den, 12.0, 5.0))
                .padding([9, 8])
                .width(Fill),
        );
    }
    col.into()
}
/// Initial loading skeleton for the Library view (3 document cards + 8-tile 4-column square media grid).
pub(crate) fn library(pal: &AppTheme, phase: f32) -> Element<'static, Message> {
    let bg_chip = pal.bg_chip;

    let mut docs = column![bar(pal, phase, 0.0, Length::Fixed(52.0), 15.0, 4.0)].spacing(8);
    for (i, (title_w, sub_w)) in [(220.0, 340.0), (185.0, 290.0), (245.0, 310.0)]
        .iter()
        .enumerate()
    {
        let st = 0.04 + i as f32 * 0.055;
        let card = container(
            row![
                bar(pal, phase, st, Length::Fixed(20.0), 20.0, 6.0),
                column![
                    bar(pal, phase, st + 0.02, Length::Fixed(*title_w), 13.0, 4.0),
                    bar(pal, phase, st + 0.04, Length::Fixed(*sub_w), 11.0, 4.0),
                ]
                .spacing(6)
                .width(Fill),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding([13, 16])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_chip)),
            border: Border {
                radius: 14.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });
        docs = docs.push(card);
    }

    let mut media = column![bar(pal, phase, 0.22, Length::Fixed(58.0), 15.0, 4.0)].spacing(10);
    for row_idx in 0..2 {
        let mut r = row![].spacing(6).width(Fill);
        for col_idx in 0..4 {
            let st = 0.25 + (row_idx * 4 + col_idx) as f32 * 0.04;
            r = r.push(image_tile(pal, phase, st, 164.0, 12.0));
        }
        media = media.push(r);
    }

    column![docs, media].spacing(20).width(Fill).into()
}
/// Shimmer loading block for an individual media / Image Studio thumbnail tile.
pub(crate) fn image_tile(
    pal: &AppTheme,
    phase: f32,
    stagger: f32,
    height: f32,
    radius: f32,
) -> Element<'static, Message> {
    let bg = shimmer_bg(pal, phase, stagger);
    container(space::horizontal())
        .width(Fill)
        .height(Length::Fixed(height))
        .style(move |_| container::Style {
            background: Some(bg),
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}
/// Shimmer loading card + centered mini spinner for generated images in Markdown/chat.
pub(crate) fn markdown_image<'a>(
    pal: &AppTheme,
    phase: f32,
    label: &'a str,
) -> Element<'a, Message> {
    let bg = shimmer_bg(pal, phase, 0.0);
    let badge_bg = if pal.is_dark {
        Color::from_rgba(0.0, 0.0, 0.0, 0.36)
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, 0.72)
    };
    let text_secondary = pal.text_secondary;
    let radius = iced::border::Radius {
        top_left: 13.0,
        top_right: 13.0,
        bottom_right: 0.0,
        bottom_left: 0.0,
    };

    let shimmer_layer = container(space::horizontal())
        .width(Fill)
        .height(Length::Fixed(180.0))
        .style(move |_| container::Style {
            background: Some(bg),
            border: Border {
                radius,
                ..Border::default()
            },
            ..container::Style::default()
        });

    let pill = container(inline(pal, phase, label, 12.5, text_secondary))
        .padding([7, 14])
        .style(move |_| container::Style {
            background: Some(Background::Color(badge_bg)),
            border: Border {
                radius: 16.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });

    stack![
        shimmer_layer,
        container(pill)
            .width(Fill)
            .height(Length::Fixed(180.0))
            .center(Fill),
    ]
    .width(Fill)
    .height(Length::Fixed(180.0))
    .into()
}
