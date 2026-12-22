use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Background, Border, Color, Element, Fill};

use crate::i18n::t;
use crate::icons::Icon;
use crate::theme::font_medium;
use crate::{App, Message, ghost_btn_style, truncate_single_line};

impl App {
    /// Inline compact `Edited <file> +A -D` rows and `N files changed +A -D [Review]` card in chat.
    pub(crate) fn view_inline_file_edits_and_review(&self) -> Option<Element<'_, Message>> {
        let conv_id = self.active_conv_id.as_deref()?;
        let diffs = self.inspector.diffs_for(conv_id)?;
        if diffs.files.is_empty() {
            return None;
        }

        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let is_dark = pal.is_dark;

        let add_fg = if is_dark {
            Color::from_rgb(0.46, 0.88, 0.58)
        } else {
            Color::from_rgb(0.10, 0.50, 0.22)
        };
        let del_fg = if is_dark {
            Color::from_rgb(0.96, 0.48, 0.48)
        } else {
            Color::from_rgb(0.72, 0.14, 0.16)
        };

        let mut col = column![].spacing(5).width(Fill);

        let n = diffs.files.len();
        let files_label = if n == 1 {
            format!("1 {}", t(loc, "file changed"))
        } else {
            format!("{n} {}", t(loc, "files changed"))
        };
        let expanded = self.inspector.files_list_expanded;

        let review_btn = button(
            row![
                Icon::Canvas.view(13.0, text_primary),
                text(t(loc, "Review"))
                    .size(12.0)
                    .font(font_medium())
                    .color(text_primary),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .on_press(Message::OpenInspectorReviewAll)
        .padding([4, 10])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if hovered { bg_hover } else { bg_chip })),
                text_color: text_primary,
                border: Border {
                    radius: 8.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..button::Style::default()
            }
        });

        let summary_card = container(
            row![
                button(
                    row![
                        text(files_label)
                            .size(12.5)
                            .font(font_medium())
                            .color(text_primary),
                        text(format!("+{}", diffs.total_added))
                            .size(12.5)
                            .font(font_medium())
                            .color(add_fg),
                        text(format!("-{}", diffs.total_removed))
                            .size(12.5)
                            .font(font_medium())
                            .color(del_fg),
                        if expanded {
                            Icon::ChevronDown.view(13.5, text_muted)
                        } else {
                            Icon::ChevronRight.view(13.5, text_muted)
                        },
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::ToggleChangedFilesList)
                .padding([3, 6])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 7.0)),
                space::horizontal(),
                review_btn,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Fill),
        )
        .padding([7, 12])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_composer)),
            border: Border {
                radius: 12.0.into(),
                width: 1.0,
                color: border_subtle,
            },
            ..container::Style::default()
        });

        col = col.push(summary_card);

        if expanded {
            let mut list_col = column![].spacing(2).width(Fill);
            for f in &diffs.files {
                let row_btn = button(
                    row![
                        text(t(loc, "Edited")).size(12.0).color(text_muted),
                        Icon::Canvas.view(12.5, text_secondary),
                        text(&f.display_name)
                            .size(12.5)
                            .font(font_medium())
                            .color(text_primary),
                        text(format!("+{}", f.added))
                            .size(12.0)
                            .font(font_medium())
                            .color(add_fg),
                        text(format!("-{}", f.removed))
                            .size(12.0)
                            .font(font_medium())
                            .color(del_fg),
                        space::horizontal(),
                        Icon::ChevronRight.view(13.0, text_muted),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .width(Fill),
                )
                .on_press(Message::OpenInspectorFileDiff(f.path.clone()))
                .padding([4, 10])
                .width(Fill)
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0));
                list_col = list_col.push(row_btn);
            }
            col = col.push(
                container(list_col)
                    .padding([4, 4])
                    .width(Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 10.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
            );
        }

        Some(col.into())
    }

    /// Inline `N tasks running` bar + expandable `Background Tasks` popover in chat.
    pub(crate) fn view_inline_bg_tasks_bar(&self) -> Option<Element<'_, Message>> {
        let conv_id = self.active_conv_id.as_deref()?;
        let tasks = self.inspector.tasks_for(conv_id);
        if tasks.is_empty() {
            return None;
        }
        let running_count = tasks.iter().filter(|t| t.is_running()).count();
        if running_count == 0 && !self.inspector.tasks_popover_open {
            return None;
        }

        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let success = pal.success;
        let danger = pal.danger;

        let summary_text = if running_count == 1 {
            format!("1 {}", t(loc, "task running"))
        } else if running_count > 1 {
            format!("{running_count} {}", t(loc, "tasks running"))
        } else {
            format!("{} {}", tasks.len(), t(loc, "background tasks"))
        };

        let trigger = button(
            row![
                if running_count > 0 {
                    Icon::Progress.view(13.0, accent)
                } else {
                    Icon::Check.view(13.0, success)
                },
                text(summary_text)
                    .size(12.5)
                    .font(font_medium())
                    .color(if running_count > 0 {
                        text_primary
                    } else {
                        text_secondary
                    }),
                Icon::ChevronDown.view(13.0, text_muted),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .on_press(Message::ToggleBgTasksPopover)
        .padding([4, 8])
        .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0));

        let mut wrap = column![trigger].spacing(6).width(Fill);

        if self.inspector.tasks_popover_open {
            let mut pop_col = column![
                text(t(loc, "Background Tasks"))
                    .size(12.0)
                    .font(font_medium())
                    .color(text_secondary),
            ]
            .spacing(4)
            .width(Fill);

            for task in tasks.iter().take(12) {
                let status_icon = match task.status.as_str() {
                    "running" => Icon::Progress.view(13.0, accent),
                    "done" => Icon::Check.view(13.0, success),
                    _ => Icon::Close.view(13.0, danger),
                };
                let title = truncate_single_line(task.display_title(), 60);
                let task_btn = button(
                    row![
                        status_icon,
                        text(title).size(12.5).color(text_primary).width(Fill),
                        text(format!("{}L", task.line_count))
                            .size(11.0)
                            .color(text_muted),
                        Icon::ChevronRight.view(13.0, text_muted),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center)
                    .width(Fill),
                )
                .on_press(Message::OpenInspectorTask(task.id.clone()))
                .padding([5, 8])
                .width(Fill)
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0));
                pop_col = pop_col.push(task_btn);
            }

            wrap = wrap.push(
                container(pop_col)
                    .padding([8, 10])
                    .width(Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 12.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
            );
        }

        Some(wrap.into())
    }
}
