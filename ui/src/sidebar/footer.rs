#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_sidebar_footer(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_sidebar = pal.bg_sidebar;
        let bg_hover = pal.bg_hover;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;

        // 5. Bottom profile bar (circular avatar + user name + plan/status + settings gear)
        let avatar_el: Element<'_, Message> = if let Some(handle) = &self.avatar_handle {
            stack![
                container(
                    image(handle.clone())
                        .width(Length::Fixed(30.0))
                        .height(Length::Fixed(30.0))
                        .content_fit(ContentFit::Cover),
                )
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(32.0))
                .center(Fill),
                canvas(AvatarCircleMask {
                    cache: &self.avatar_mask_cache,
                    bg: bg_sidebar,
                })
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(32.0)),
            ]
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .into()
        } else {
            let initial = self
                .profile
                .name
                .chars()
                .next()
                .unwrap_or('G')
                .to_string();
            let accent_fg = pal.accent_fg;
            container(
                text(initial)
                    .size(13.5)
                    .font(font_semibold())
                    .color(accent_fg),
            )
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: Some(Background::Color(accent)),
                border: Border {
                    radius: 16.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into()
        };

        let display_name = if !self.profile.name.is_empty() {
            self.profile.name.as_str()
        } else if self.daemon_connected {
            self.daemon_label.as_str()
        } else {
            t(loc, "Gemini User")
        };
        let status_row: Element<'_, Message> = if self.daemon_connecting {
            crate::loading::inline(
                pal,
                self.loading_phase,
                t(loc, "Connecting to daemon..."),
                11.0,
                text_secondary,
            )
        } else {
            let tier_label = if !self.profile.tier.is_empty() {
                self.profile.tier.as_str()
            } else if self.daemon_connected {
                t(loc, "Connected")
            } else {
                t(loc, "Offline")
            };
            let (remote_dot_color, remote_status_label) =
                if !self.remote_status.current_tool.is_empty() {
                    let tool = truncate_single_line(&self.remote_status.current_tool, 40);
                    (
                        accent,
                        match loc {
                            crate::i18n::Locale::Ko => crate::i18n::ko_fmt1("running", &tool),
                            crate::i18n::Locale::En => format!("Running: {tool}"),
                            crate::i18n::Locale::Ja => format!("実行中: {tool}"),
                            crate::i18n::Locale::Zh => format!("运行中: {tool}"),
                            crate::i18n::Locale::Ru => format!("Выполняется: {tool}"),
                        },
                    )
                } else if self.remote_status.remote_enabled && self.remote_status.punctual_connected
                {
                    (pal.success, t(loc, "Remote connected").to_string())
                } else if self.remote_status.remote_enabled {
                    (text_muted, t(loc, "Remote idle").to_string())
                } else if self.daemon_connected {
                    (text_muted, t(loc, "Remote off").to_string())
                } else {
                    (pal.danger, t(loc, "Daemon offline").to_string())
                };
            let remote_dot = container(space::horizontal())
                .width(Length::Fixed(7.0))
                .height(Length::Fixed(7.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(remote_dot_color)),
                    border: Border {
                        radius: 4.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                });
            // Put status first in a wrapping row: when space is tight, the static tier label wraps to
            // a second clipped line while the remote status stays visible without overlapping the gear button.
            let remote_status_label =
                truncate_single_line(&remote_status_label, footer_status_units(self.sidebar_width));
            let status_item = row![
                remote_dot,
                text(remote_status_label)
                    .size(11.0)
                    .color(text_secondary)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(4)
            .align_y(Alignment::Center);
            let tier_item = row![
                text("·").size(11.0).color(text_muted),
                text(tier_label)
                    .size(11.0)
                    .color(text_secondary)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(4)
            .align_y(Alignment::Center);
            container(
                row![status_item, tier_item]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .wrap()
                    .vertical_spacing(FOOTER_STATUS_LINE_HEIGHT),
            )
            .height(Length::Fixed(FOOTER_STATUS_LINE_HEIGHT))
            .clip(true)
            .into()
        };

        let profile_trigger = button(
            row![
                avatar_el,
                column![
                    text(truncate_single_line(
                        display_name,
                        sidebar_text_units(self.sidebar_width, 18),
                    ))
                        .size(13.5)
                        .font(font_medium())
                        .color(text_strong)
                        .wrapping(text::Wrapping::None),
                    status_row,
                ]
                .spacing(2),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .on_press(Message::ToggleSettingsMenu)
        .padding([4, 6])
        .width(Fill)
        .clip(true)
        .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 12.0));

        let usage_open = self.active_section == ActiveSection::UsageLimits;
        let usage_ring_btn = self.view_usage_limits_ring_button(usage_open);
        let profile_bar = container(
            row![profile_trigger, usage_ring_btn]
                .spacing(6)
                .align_y(Alignment::Center),
        )
        .padding(Padding {
            top: 8.0,
            right: 4.0,
            bottom: 4.0,
            left: 6.0,
        })
        .width(Fill);

        profile_bar.into()
    }
}
