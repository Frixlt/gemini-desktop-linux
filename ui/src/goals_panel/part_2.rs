#![allow(unused_imports)]
use super::*;
use std::collections::{HashMap, HashSet};

use iced::widget::{button, column, container, row, space, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Fill};

use crate::i18n::t;
use crate::icons::Icon;
use crate::ipc_inspector::{GoalItem, GoalState};
use crate::theme::font_medium;
use crate::{App, Message, ghost_btn_style, truncate_single_line};


impl App {
    /// Inline `· ◔ X/Y steps` badge displayed next to "Worked for ..." in chat.
    #[allow(dead_code)]
    pub(crate) fn view_goals_steps_badge(&self) -> Option<Element<'_, Message>> {
        let conv_id = self.active_conv_id.as_deref()?;
        let state = self.goals.state_for(conv_id)?;
        let (done, total) = count_steps(state);
        if total == 0 && state.main_goal.trim().is_empty() {
            return None;
        }
        let loc = self.locale;
        let pal = &self.palette;
        let text_secondary = pal.text_secondary;
        let bg_hover = pal.bg_hover;
        let accent = pal.accent;
        let success = pal.success;

        let all_done = total > 0 && done == total;
        let label = if total > 0 {
            format!("{done}/{total} {}", t(loc, "steps"))
        } else {
            t(loc, "Goals").to_string()
        };

        let icon = if all_done {
            Icon::Check.view(12.5, success)
        } else {
            Icon::Progress.view(12.5, accent)
        };

        Some(
            button(
                row![
                    icon,
                    text(label).size(12.0).font(font_medium()).color(text_secondary),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press(Message::ToggleGoalsCollapsed)
            .padding([2, 6])
            .style(move |_, status| ghost_btn_style(status, bg_hover, text_secondary, 8.0))
            .into(),
        )
    }

    /// Collapsible Goals & Checklist card shown in the active chat.
    pub(crate) fn view_goals_card(&self) -> Option<Element<'_, Message>> {
        let conv_id = self.active_conv_id.as_deref()?;
        let state = self.goals.state_for(conv_id);
        let has_content = state.is_some_and(|s| !s.main_goal.trim().is_empty() || !s.items.is_empty());
        if !has_content && !self.goals.editor_open {
            return None;
        }

        let loc = self.locale;
        let pal = &self.palette;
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

        let is_collapsed = self.goals.collapsed_by_conv.contains(conv_id) && !self.goals.editor_open;
        let is_paused = self.goals.is_paused(conv_id);
        let (done, total) = state.map(count_steps).unwrap_or((0, 0));
        let auto_continue = state.is_some_and(|s| s.auto_continue);
        let goal_verified = state.is_some_and(|s| s.goal_verified);
        let main_goal = state.map(|s| s.main_goal.trim()).unwrap_or("");
        let auto_used = state.map(|s| s.auto_turns_used).unwrap_or(0);
        let auto_max = state
            .map(|s| if s.max_auto_turns > 0 { s.max_auto_turns } else { DEFAULT_MAX_AUTO_TURNS })
            .unwrap_or(DEFAULT_MAX_AUTO_TURNS);

        let header_title = if !main_goal.is_empty() {
            truncate_single_line(main_goal, 64)
        } else {
            t(loc, "Goals & Tasks").to_string()
        };

        let mut header_row = row![
            button(
                row![
                    if goal_verified {
                        Icon::Check.view(13.5, success)
                    } else {
                        Icon::Progress.view(13.5, accent)
                    },
                    text(header_title)
                        .size(12.5)
                        .font(font_medium())
                        .color(text_primary),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(Message::ToggleGoalsCollapsed)
            .padding([3, 6])
            .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .width(Fill);

        if total > 0 {
            header_row = header_row.push(
                container(
                    text(format!("{done}/{total}"))
                        .size(11.0)
                        .font(font_medium())
                        .color(text_secondary),
                )
                .padding([1, 7])
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg_chip)),
                    border: Border {
                        radius: 9.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }),
            );
        }

        header_row = header_row.push(space::horizontal());

        if auto_continue {
            let loop_label = if is_paused {
                t(loc, "Paused").to_string()
            } else {
                format!("{} {auto_used}/{auto_max}", t(loc, "Auto"))
            };
            header_row = header_row.push(
                button(
                    text(loop_label)
                        .size(11.0)
                        .font(font_medium())
                        .color(if is_paused { text_muted } else { accent }),
                )
                .on_press(Message::ToggleGoalLoopPause)
                .padding([2, 7])
                .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 8.0)),
            );
        }

        header_row = header_row
            .push(
                button(Icon::Edit.view(13.0, text_secondary))
                    .on_press(Message::ToggleGoalsEditor)
                    .padding([3, 6])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_secondary, 7.0)),
            )
            .push(
                button(if is_collapsed {
                    Icon::ChevronDown.view(13.5, text_muted)
                } else {
                    Icon::ChevronUp.view(13.5, text_muted)
                })
                .on_press(Message::ToggleGoalsCollapsed)
                .padding([3, 5])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_muted, 7.0)),
            );

        let mut card_col = column![header_row].spacing(6).width(Fill);

        if !is_collapsed {
            if let Some(st) = state {
                for item in &st.items {
                    let is_done = item.status == "done";
                    let is_in_progress = item.status == "in_progress";
                    let status_glyph: Element<'_, Message> = if is_done {
                        Icon::Check.view(13.5, text_muted).into()
                    } else if is_in_progress {
                        Icon::Progress.view(13.5, accent).into()
                    } else {
                        text("○").size(13.0).color(text_muted).into()
                    };
                    let item_color = if is_done {
                        text_muted
                    } else if is_in_progress {
                        text_primary
                    } else {
                        text_secondary
                    };

                    let item_content = row![
                        status_glyph,
                        text(&item.text)
                            .size(13.0)
                            .font(if is_in_progress {
                                font_medium()
                            } else {
                                crate::theme::font_regular()
                            })
                            .color(item_color)
                            .width(Fill),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .width(Fill);

                    let item_el: Element<'_, Message> = if self.goals.editor_open {
                        button(item_content)
                            .on_press(Message::ToggleGoalItemStatus(item.id.clone()))
                            .padding([3, 6])
                            .width(Fill)
                            .style(move |_, status| {
                                ghost_btn_style(status, bg_hover, item_color, 7.0)
                            })
                            .into()
                    } else {
                        container(item_content).padding([3, 6]).width(Fill).into()
                    };

                    let mut item_row = row![item_el]
                        .spacing(4)
                        .align_y(Alignment::Center)
                        .width(Fill);

                    if self.goals.editor_open {
                        item_row = item_row.push(
                            button(Icon::Trash.view(12.5, Color { a: 0.85, ..danger }))
                                .on_press(Message::DeleteGoalItem(item.id.clone()))
                                .padding([3, 5])
                                .style(move |_, status| {
                                    ghost_btn_style(status, bg_hover, danger, 6.0)
                                }),
                        );
                    }
                    card_col = card_col.push(item_row);
                }
            }

            if self.goals.editor_open {
                let goal_input = text_input(t(loc, "Main goal..."), &self.goals.main_goal_draft)
                    .on_input(Message::GoalMainDraftChanged)
                    .on_submit(Message::SaveMainGoal)
                    .size(12.5)
                    .padding([5, 8])
                    .width(Fill)
                    .style(move |_, _| text_input::Style {
                        background: Background::Color(bg_chip),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        icon: text_secondary,
                        placeholder: text_muted,
                        value: text_primary,
                        selection: bg_hover,
                    });
                let save_goal_btn = button(
                    text(t(loc, "Save"))
                        .size(11.5)
                        .font(font_medium())
                        .color(accent),
                )
                .on_press(Message::SaveMainGoal)
                .padding([5, 10])
                .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 8.0));

                let task_input = text_input(t(loc, "Add task..."), &self.goals.new_task_draft)
                    .on_input(Message::GoalNewTaskDraftChanged)
                    .on_submit(Message::AddGoalTask)
                    .size(12.5)
                    .padding([5, 8])
                    .width(Fill)
                    .style(move |_, _| text_input::Style {
                        background: Background::Color(bg_chip),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        icon: text_secondary,
                        placeholder: text_muted,
                        value: text_primary,
                        selection: bg_hover,
                    });
                let add_task_btn = button(Icon::Plus.view(14.0, accent))
                    .on_press(Message::AddGoalTask)
                    .padding([5, 8])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 8.0));

                let auto_btn = button(
                    row![
                        if auto_continue {
                            Icon::Check.view(12.5, accent)
                        } else {
                            Icon::Close.view(12.5, text_muted)
                        },
                        text(t(loc, "Auto-continue until goal verified"))
                            .size(11.5)
                            .color(if auto_continue { accent } else { text_secondary }),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::ToggleGoalAutoContinue)
                .padding([4, 8])
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0));

                card_col = card_col
                    .push(row![goal_input, save_goal_btn].spacing(6).align_y(Alignment::Center))
                    .push(row![task_input, add_task_btn].spacing(6).align_y(Alignment::Center))
                    .push(row![auto_btn, space::horizontal()].align_y(Alignment::Center));
            }
        }

        Some(
            container(card_col)
                .padding([8, 12])
                .width(Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg_composer)),
                    border: Border {
                        radius: 12.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    ..container::Style::default()
                })
                .into(),
        )
    }
}
