#![allow(unused_imports)]
use crate::i18n::{LanguagePref, Locale, t};
use crate::icons::Icon;
use crate::theme::{ThemeMode, font_medium, font_regular};
use crate::{
    ActiveSection, App, CONTENT_MAX_WIDTH, ComposerMode, ConvFilter, FEATURE_MODE_CANVAS,
    FEATURE_MODE_DEEP_RESEARCH, FEATURE_MODE_GUIDED_LEARNING, FEATURE_MODE_IMAGE,
    FEATURE_MODE_MUSIC, FEATURE_MODE_VIDEO, Message, THINKING_HIGH, THINKING_LOW, THINKING_MEDIUM,
    WELCOME_MAX_WIDTH, ghost_btn_style, truncate_single_line,
};
use iced::widget::{button, column, container, mouse_area, row, space, stack, text};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length, Padding, Shadow, Vector};


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;
mod part_3;
#[allow(unused_imports)]
pub use part_3::*;
mod part_4;
#[allow(unused_imports)]
pub use part_4::*;
mod part_5;
#[allow(unused_imports)]
pub use part_5::*;
mod part_6;
#[allow(unused_imports)]
pub use part_6::*;

pub(super) fn popover_card<'a>(
    content: impl Into<Element<'a, Message>>,
    width: f32,
    bg: Color,
    border_subtle: Color,
    is_dark: bool,
) -> container::Container<'a, Message> {
    let shadow_alpha = if is_dark { 0.45 } else { 0.14 };
    container(content)
        .width(Length::Fixed(width))
        .padding(8)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                radius: 16.0.into(),
                width: 1.0,
                color: border_subtle,
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, shadow_alpha),
                offset: Vector::new(0.0, 8.0),
                blur_radius: 26.0,
            },
            ..container::Style::default()
        })
}
pub(super) fn popover_divider<'a>(color: Color) -> Element<'a, Message> {
    container(space::horizontal())
        .width(Fill)
        .height(Length::Fixed(1.0))
        .padding([4, 0])
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            ..container::Style::default()
        })
        .into()
}
pub(crate) fn more_popover_top(sidebar_scroll_y: f32, window_height: f32) -> f32 {
    let est_menu_h = 96.0;
    let max_top = (window_height - est_menu_h - 20.0).max(56.0);
    (235.0 - sidebar_scroll_y).clamp(56.0, max_top)
}
pub(crate) fn filter_popover_top(
    notebooks_len: usize,
    sidebar_scroll_y: f32,
    window_height: f32,
) -> f32 {
    let nb_visible = notebooks_len.min(3) as f32;
    let raw_top = 50.0 + 214.0 + (100.0 + nb_visible * 33.0) + 44.0 - sidebar_scroll_y;
    let est_menu_h = 296.0;
    let max_top = (window_height - est_menu_h - 20.0).max(56.0);
    raw_top.clamp(56.0, max_top)
}
impl App {
    /// Computes the bottom offset for composer-anchored popovers based on the current line count.
    pub(super) fn composer_popover_bottom_offset(&self, base_offset: f32) -> f32 {
        let lines = self.composer.line_count().max(1);
        let extra_lines = lines.saturating_sub(1).min(8) as f32;
        let line_height = 20.0_f32;
        base_offset + extra_lines * line_height
    }
    /// Tools/attachments floating popover shown when clicking `+` in the composer (branches for chat/task mode).
    pub(crate) fn view_tools_popover_overlay<'a>(
        &'a self,
        is_welcome_view: bool,
    ) -> Element<'a, Message> {
        let pal = &self.palette;
        let loc = self.locale;
        let bg_popover = pal.bg_popover;
        let bg_hover = pal.bg_hover;
        let accent_soft = pal.accent_soft;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let accent = pal.accent;

        let menu_item = |icon: Icon,
                         label: &'static str,
                         active: bool,
                         trailing: Option<Element<'a, Message>>,
                         msg: Message|
         -> button::Button<'a, Message> {
            let mut r = row![
                icon.view(16.0, if active { accent } else { text_primary }),
                text(label)
                    .size(13.5)
                    .font(if active { font_medium() } else { font_regular() })
                    .color(if active { accent } else { text_primary }),
                space::horizontal(),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if let Some(tr) = trailing {
                r = r.push(tr);
            }
            button(r)
                .on_press(msg)
                .width(Fill)
                .padding([8, 12])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: if active {
                            Some(Background::Color(accent_soft))
                        } else if hovered {
                            Some(Background::Color(bg_hover))
                        } else {
                            None
                        },
                        text_color: text_primary,
                        border: Border {
                            radius: 10.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                })
        };

        let mut list = column![
            menu_item(
                Icon::AttachFile,
                t(loc, "Upload files"),
                false,
                None,
                Message::OpenFilePicker,
            ),
            menu_item(
                Icon::Drive,
                t(loc, "Add from Drive"),
                false,
                None,
                Message::OpenExternalUrl("https://drive.google.com".into()),
            ),
            menu_item(
                Icon::ScreenShare,
                t(loc, "Attach screenshot"),
                false,
                Some(Icon::ChevronRight.view(14.0, text_secondary).into()),
                Message::ToggleScreenshotMenu,
            ),
        ]
        .spacing(2);

        let cu_on = self.computer_use.attached;
        list = list.push(menu_item(
            Icon::Cursor,
            t(loc, "Computer use"),
            cu_on,
            cu_on.then(|| Icon::Check.view(15.0, accent).into()),
            Message::ComputerUse(if cu_on {
                crate::computer_use::Msg::Detach
            } else {
                crate::computer_use::Msg::Pick
            }),
        ));

        if self.composer_mode == ComposerMode::Task {
            let dev_name = self
                .selected_target_device()
                .map(|d| truncate_single_line(&d.device_name, 14))
                .unwrap_or_else(|| t(loc, "Select device").into());
            list = list.push(popover_divider(border_subtle));
            list = list.push(menu_item(
                Icon::Laptop,
                t(loc, "Run on desktop"),
                false,
                Some(
                    row![
                        text(dev_name).size(11.5).color(text_secondary),
                        Icon::ChevronRight.view(14.0, text_secondary),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .into(),
                ),
                Message::ToggleDeviceMenu,
            ));
        } else {
            let fm = self.selected_feature_mode;
            let check_if = |m: i32| -> Option<Element<'_, Message>> {
                if fm == m {
                    Some(Icon::Check.view(15.0, accent).into())
                } else {
                    None
                }
            };
            list = list.push(popover_divider(border_subtle));
            list = list
                .push(menu_item(
                    Icon::Image,
                    t(loc, "Create image"),
                    fm == FEATURE_MODE_IMAGE,
                    check_if(FEATURE_MODE_IMAGE),
                    Message::SelectFeatureMode(FEATURE_MODE_IMAGE),
                ))
                .push(menu_item(
                    Icon::Video,
                    t(loc, "Create video"),
                    fm == FEATURE_MODE_VIDEO,
                    check_if(FEATURE_MODE_VIDEO),
                    Message::SelectFeatureMode(FEATURE_MODE_VIDEO),
                ))
                .push(menu_item(
                    Icon::Music,
                    t(loc, "Create music"),
                    fm == FEATURE_MODE_MUSIC,
                    check_if(FEATURE_MODE_MUSIC),
                    Message::SelectFeatureMode(FEATURE_MODE_MUSIC),
                ))
                .push(menu_item(
                    Icon::Canvas,
                    "Canvas",
                    fm == FEATURE_MODE_CANVAS,
                    check_if(FEATURE_MODE_CANVAS),
                    Message::SelectFeatureMode(FEATURE_MODE_CANVAS),
                ))
                .push(menu_item(
                    Icon::Research,
                    "Deep Research",
                    fm == FEATURE_MODE_DEEP_RESEARCH,
                    check_if(FEATURE_MODE_DEEP_RESEARCH),
                    Message::SelectFeatureMode(FEATURE_MODE_DEEP_RESEARCH),
                ))
                .push(menu_item(
                    Icon::Book,
                    t(loc, "Guided Learning"),
                    fm == FEATURE_MODE_GUIDED_LEARNING,
                    check_if(FEATURE_MODE_GUIDED_LEARNING),
                    Message::SelectFeatureMode(FEATURE_MODE_GUIDED_LEARNING),
                ));

            list = list.push(popover_divider(border_subtle));
            let pi_on = self.personal_intelligence;
            let pi_badge = container(
                text(if pi_on { t(loc, "On") } else { "Labs" })
                    .size(11)
                    .font(font_medium())
                    .color(if pi_on { accent } else { text_secondary }),
            )
            .padding([2, 7])
            .style(move |_| container::Style {
                background: Some(Background::Color(if pi_on { accent_soft } else { pal.bg_chip })),
                border: Border {
                    radius: 8.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            });
            list = list.push(menu_item(
                Icon::Sparkle,
                t(loc, "Personal Intelligence"),
                pi_on,
                Some(pi_badge.into()),
                Message::TogglePersonalIntelligence,
            ));
            list = list.push(menu_item(
                Icon::Laptop,
                t(loc, "Task mode"),
                false,
                None,
                Message::SetComposerMode(ComposerMode::Task),
            ));
        }

        let card = popover_card(list, 260.0, bg_popover, border_subtle, pal.is_dark);
        let backdrop = mouse_area(container(space::horizontal()).width(Fill).height(Fill))
            .on_press(Message::CloseToolsMenu);

        let max_w = if is_welcome_view {
            WELCOME_MAX_WIDTH
        } else {
            CONTENT_MAX_WIDTH
        };
        let aligned_row = container(
            container(row![card, space::horizontal()].width(Fill))
                .max_width(max_w)
                .width(Fill),
        )
        .padding(Padding {
            top: 0.0,
            right: 24.0,
            bottom: 0.0,
            left: 28.0,
        })
        .center_x(Fill)
        .width(Fill);

        let positioned: Element<'_, Message> = if is_welcome_view {
            column![
                space::vertical().height(Length::FillPortion(54)),
                container(aligned_row)
                    .width(Fill)
                    .height(Length::FillPortion(46)),
            ]
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            column![
                space::vertical().height(Fill),
                aligned_row,
                space::vertical().height(Length::Fixed(self.composer_popover_bottom_offset(94.0))),
            ]
            .width(Fill)
            .height(Fill)
            .into()
        };

        let _ = text_strong;
        stack![backdrop, positioned].width(Fill).height(Fill).into()
    }
}
