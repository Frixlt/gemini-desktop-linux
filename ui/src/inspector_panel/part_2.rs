#![allow(unused_imports)]
use super::*;
use std::collections::HashMap;

use iced::widget::{button, column, container, row, scrollable, space, text};
use iced::{Alignment, Background, Border, Element, Fill, Font, Length};

use crate::diff_viewer;
use crate::i18n::t;
use crate::icons::Icon;
use crate::ipc_inspector::{DiffsListResponse, TaskInfo};
use crate::theme::{AppTheme, font_medium};
use crate::{App, Message, ghost_btn_style, truncate_single_line};


impl App {
    /// Unified Right Inspector Side Panel (Background Task Output + File Diff / Review).
    pub(crate) fn view_inspector_panel(&self) -> Option<Element<'_, Message>> {
        if !self.inspector.open {
            return None;
        }
        let conv_id = self.active_conv_id.as_deref().unwrap_or("");
        let loc = self.locale;
        let pal = &self.palette;
        let bg_sidebar = pal.bg_sidebar;
        let bg_composer = pal.bg_composer;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let success = pal.success;
        let danger = pal.danger;

        let is_task_tab = matches!(self.inspector.active_tab, Some(InspectorTab::TaskOutput(_)));
        let is_diff_tab = matches!(
            self.inspector.active_tab,
            Some(InspectorTab::FileDiff(_) | InspectorTab::ReviewAll)
        );

        let tasks = self.inspector.tasks_for(conv_id);
        let diffs = self.inspector.diffs_for(conv_id);

        let tab_task_target = tasks.first().map(|t| t.id.clone());
        let tab_diff_target = diffs.and_then(|d| d.files.first()).map(|f| f.path.clone());

        let header = container(
            row![
                button(
                    text(t(loc, "Background Task Output"))
                        .size(12.0)
                        .font(font_medium())
                        .color(if is_task_tab { text_primary } else { text_muted }),
                )
                .on_press_maybe(tab_task_target.map(Message::OpenInspectorTask))
                .padding([5, 9])
                .style(move |_, status| {
                    if is_task_tab {
                        button::Style {
                            background: Some(Background::Color(bg_chip)),
                            text_color: text_primary,
                            border: Border {
                                radius: 8.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }
                    } else {
                        ghost_btn_style(status, bg_hover, text_muted, 8.0)
                    }
                }),
                button(
                    text(t(loc, "Review Diff"))
                        .size(12.0)
                        .font(font_medium())
                        .color(if is_diff_tab { text_primary } else { text_muted }),
                )
                .on_press_maybe(tab_diff_target.map(Message::OpenInspectorFileDiff))
                .padding([5, 9])
                .style(move |_, status| {
                    if is_diff_tab {
                        button::Style {
                            background: Some(Background::Color(bg_chip)),
                            text_color: text_primary,
                            border: Border {
                                radius: 8.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }
                    } else {
                        ghost_btn_style(status, bg_hover, text_muted, 8.0)
                    }
                }),
                space::horizontal(),
                button(Icon::Close.view(14.0, text_secondary))
                    .on_press(Message::CloseInspectorPanel)
                    .padding([4, 6])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_secondary, 7.0)),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Fill),
        )
        .padding([10, 12])
        .width(Fill)
        .style(move |_| container::Style {
            border: Border {
                width: 0.0,
                color: border_subtle,
                ..Border::default()
            },
            ..container::Style::default()
        });

        let body: Element<'_, Message> = match &self.inspector.active_tab {
            Some(InspectorTab::TaskOutput(task_id)) => {
                let output_entry = self.inspector.task_outputs.get(task_id);
                let info = output_entry
                    .map(|(t, _)| t)
                    .or_else(|| tasks.iter().find(|t| &t.id == task_id));
                let lines: &[String] = output_entry.map(|(_, l)| l.as_slice()).unwrap_or(&[]);

                let mut left_col = column![].spacing(8).width(Fill).height(Fill);

                if let Some(ti) = info {
                    let cmd_text = if !ti.command.is_empty() {
                        ti.command.as_str()
                    } else {
                        ti.display_title()
                    };
                    let mut cmd_hdr = row![
                        button(
                            row![
                                if self.inspector.command_expanded {
                                    Icon::ChevronDown.view(13.0, text_muted)
                                } else {
                                    Icon::ChevronRight.view(13.0, text_muted)
                                },
                                text(t(loc, "Command"))
                                    .size(12.0)
                                    .font(font_medium())
                                    .color(text_secondary),
                            ]
                            .spacing(5)
                            .align_y(Alignment::Center),
                        )
                        .on_press(Message::ToggleInspectorCommand)
                        .padding([2, 4])
                        .style(move |_, status| {
                            ghost_btn_style(status, bg_hover, text_secondary, 6.0)
                        }),
                        space::horizontal(),
                        button(Icon::Copy.view(13.0, text_secondary))
                            .on_press(Message::CopyText(cmd_text.to_string()))
                            .padding([3, 6])
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, text_secondary, 6.0)
                            }),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .width(Fill);

                    if ti.is_running() {
                        cmd_hdr = cmd_hdr.push(
                            button(
                                row![
                                    Icon::Stop.view(12.0, danger),
                                    text(t(loc, "Stop"))
                                        .size(11.5)
                                        .font(font_medium())
                                        .color(danger),
                                ]
                                .spacing(4)
                                .align_y(Alignment::Center),
                            )
                            .on_press(Message::CancelBackgroundTask(ti.id.clone()))
                            .padding([3, 8])
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, danger, 7.0)
                            }),
                        );
                    }

                    let mut cmd_box = column![cmd_hdr].spacing(4).width(Fill);
                    if self.inspector.command_expanded || cmd_text.chars().count() <= 120 {
                        cmd_box = cmd_box.push(
                            text(cmd_text.to_string())
                                .font(Font::MONOSPACE)
                                .size(11.5)
                                .color(text_primary),
                        );
                    }
                    left_col = left_col.push(
                        container(cmd_box)
                            .padding([8, 10])
                            .width(Fill)
                            .style(move |_| container::Style {
                                background: Some(Background::Color(bg_composer)),
                                border: Border {
                                    radius: 8.0.into(),
                                    width: 1.0,
                                    color: border_subtle,
                                },
                                ..container::Style::default()
                            }),
                    );
                }

                let mut out_col = column![].spacing(1).width(Fill);
                if lines.is_empty() {
                    out_col = out_col.push(
                        text(t(loc, "Waiting for output..."))
                            .font(Font::MONOSPACE)
                            .size(11.5)
                            .color(text_muted),
                    );
                } else {
                    for (idx, line) in lines.iter().enumerate() {
                        out_col = out_col.push(
                            row![
                                text(format!("{:>4}", idx + 1))
                                    .font(Font::MONOSPACE)
                                    .size(11.0)
                                    .color(text_muted)
                                    .width(Length::Fixed(34.0)),
                                text(line.as_str())
                                    .font(Font::MONOSPACE)
                                    .size(11.5)
                                    .color(text_primary)
                                    .width(Fill),
                            ]
                            .spacing(8)
                            .width(Fill),
                        );
                    }
                }
                let scroll_fg = pal.text_primary;
                left_col = left_col.push(
                    container(
                        scrollable(out_col)
                            .height(Fill)
                            .width(Fill)
                            .direction(scrollable::Direction::Vertical(
                                scrollable::Scrollbar::default().width(5).scroller_width(5),
                            ))
                            .style(move |_, status| {
                                AppTheme::subtle_scrollable_style_with_fg(scroll_fg, status)
                            }),
                    )
                    .padding([8, 10])
                    .width(Fill)
                    .height(Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_composer)),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
                );

                // Task list switcher along the bottom/top if >1 task
                if tasks.len() > 1 {
                    let mut list_col = column![
                        text(t(loc, "Background Tasks"))
                            .size(11.5)
                            .font(font_medium())
                            .color(text_secondary),
                    ]
                    .spacing(3)
                    .width(Fill);
                    for tk in tasks.iter().take(8) {
                        let selected = &tk.id == task_id;
                        let icon = match tk.status.as_str() {
                            "running" => Icon::Progress.view(12.0, accent),
                            "done" => Icon::Check.view(12.0, success),
                            _ => Icon::Close.view(12.0, danger),
                        };
                        list_col = list_col.push(
                            button(
                                row![
                                    icon,
                                    text(truncate_single_line(tk.display_title(), 44))
                                        .size(11.5)
                                        .color(if selected { text_primary } else { text_secondary })
                                        .width(Fill),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center)
                                .width(Fill),
                            )
                            .on_press(Message::OpenInspectorTask(tk.id.clone()))
                            .padding([4, 7])
                            .width(Fill)
                            .style(move |_, status| {
                                if selected {
                                    button::Style {
                                        background: Some(Background::Color(bg_chip)),
                                        text_color: text_primary,
                                        border: Border {
                                            radius: 7.0.into(),
                                            ..Border::default()
                                        },
                                        ..button::Style::default()
                                    }
                                } else {
                                    ghost_btn_style(status, bg_hover, text_secondary, 7.0)
                                }
                            }),
                        );
                    }
                    left_col = left_col.push(
                        container(list_col)
                            .padding([6, 8])
                            .width(Fill)
                            .style(move |_| container::Style {
                                background: Some(Background::Color(bg_composer)),
                                border: Border {
                                    radius: 8.0.into(),
                                    width: 1.0,
                                    color: border_subtle,
                                },
                                ..container::Style::default()
                            }),
                    );
                }

                left_col.into()
            }
            Some(InspectorTab::FileDiff(file_path)) => {
                let mut diff_col = column![].spacing(8).width(Fill).height(Fill);
                if let Some(d) = diffs {
                    if d.files.len() > 1 {
                        let mut file_chips = row![].spacing(6).align_y(Alignment::Center);
                        for f in &d.files {
                            let selected = &f.path == file_path;
                            file_chips = file_chips.push(
                                button(
                                    text(format!("{} +{} -{}", f.display_name, f.added, f.removed))
                                        .size(11.5)
                                        .color(if selected { text_primary } else { text_secondary }),
                                )
                                .on_press(Message::OpenInspectorFileDiff(f.path.clone()))
                                .padding([3, 8])
                                .style(move |_, status| {
                                    if selected {
                                        button::Style {
                                            background: Some(Background::Color(bg_chip)),
                                            text_color: text_primary,
                                            border: Border {
                                                radius: 7.0.into(),
                                                ..Border::default()
                                            },
                                            ..button::Style::default()
                                        }
                                    } else {
                                        ghost_btn_style(status, bg_hover, text_secondary, 7.0)
                                    }
                                }),
                            );
                        }
                        diff_col = diff_col.push(
                            scrollable(file_chips)
                                .direction(scrollable::Direction::Horizontal(
                                    scrollable::Scrollbar::default().width(3).scroller_width(3),
                                ))
                                .width(Fill),
                        );
                    }
                    if let Some(entry) = d
                        .files
                        .iter()
                        .find(|f| &f.path == file_path)
                        .or_else(|| d.files.first())
                    {
                        let limit = self.inspector.diff_line_limit(
                            &entry.path,
                            diff_viewer::DEFAULT_DIFF_PAGE_LINES,
                        );
                        diff_col = diff_col.push(diff_viewer::view_file_diff(
                            entry,
                            &self.inspector.expanded_diff_gaps,
                            limit,
                            pal,
                            loc,
                        ));
                    }
                } else {
                    diff_col = diff_col.push(
                        text(t(loc, "No file changes yet"))
                            .size(12.5)
                            .color(text_muted),
                    );
                }
                diff_col.into()
            }
            Some(InspectorTab::ReviewAll) => {
                let mut all_col = column![].spacing(12).width(Fill);
                if let Some(d) = diffs
                    && !d.files.is_empty()
                {
                    for entry in &d.files {
                        let limit = self.inspector.diff_line_limit(
                            &entry.path,
                            diff_viewer::REVIEW_ALL_INITIAL_LINES,
                        );
                        all_col = all_col.push(diff_viewer::view_file_diff_inline(
                            entry,
                            &self.inspector.expanded_diff_gaps,
                            limit,
                            pal,
                            loc,
                        ));
                    }
                } else {
                    all_col = all_col.push(
                        text(t(loc, "No file changes yet"))
                            .size(12.5)
                            .color(text_muted),
                    );
                }
                let scroll_fg = pal.text_primary;
                scrollable(all_col)
                    .height(Fill)
                    .width(Fill)
                    .style(move |_, status| {
                        AppTheme::subtle_scrollable_style_with_fg(scroll_fg, status)
                    })
                    .into()
            }
            None => text(t(loc, "Select a task or file to inspect"))
                .size(12.5)
                .color(text_muted)
                .into(),
        };

        let sidebar_used = if self.sidebar_open { self.sidebar_width + 6.0 } else { 0.0 };
        let max_w = (self.window_width - sidebar_used - 300.0).max(320.0);
        let panel_w = self.inspector_width.clamp(320.0, max_w);
        let panel = container(
            column![header, container(body).padding([0, 12]).width(Fill).height(Fill)]
                .spacing(6)
                .width(Fill)
                .height(Fill),
        )
        .width(Length::Fixed(panel_w))
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_sidebar)),
            border: Border {
                width: 1.0,
                color: border_subtle,
                ..Border::default()
            },
            ..container::Style::default()
        });

        Some(panel.into())
    }
}
