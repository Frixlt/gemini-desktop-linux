use std::path::PathBuf;

use iced::widget::{button, column, container, row, scrollable, space, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length};

use crate::icons::Icon;
use crate::ipc_swarm::{SwarmBoardMessage, SwarmListResponse, SwarmMember, SwarmSnapshot};
use crate::theme::{font_medium, font_semibold};
use crate::{App, Message, ghost_btn_style};

pub const SWARM_PANEL_WIDTH: f32 = 388.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SwarmTab {
    #[default]
    Overview,
    Board,
}

#[derive(Debug, Default)]
pub struct SwarmPanelState {
    pub open: bool,
    pub active_tab: SwarmTab,
    pub loading: bool,
    pub posting: bool,
    pub stopping: bool,
    pub error: Option<String>,
    pub list: SwarmListResponse,
    pub selected_swarm_id: Option<String>,
    pub snapshot: Option<SwarmSnapshot>,
    pub channel_filter: Option<String>,
    pub post_draft: String,
}

impl SwarmPanelState {
    pub fn active_channel_for_post(&self) -> String {
        self.channel_filter
            .clone()
            .filter(|c| !c.trim().is_empty())
            .unwrap_or_else(|| "main".to_string())
    }
}

impl App {
    /// Right-hand Swarm monitoring & peer-to-peer control panel (Overview + Board).
    pub(crate) fn view_swarm_panel(&self) -> Option<Element<'_, Message>> {
        if !self.swarm.open {
            return None;
        }
        let pal = &self.palette;
        let bg_sidebar = pal.bg_sidebar;
        let bg_composer = pal.bg_composer;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let success = pal.success;
        let danger = pal.danger;

        let active_slots = self
            .swarm
            .snapshot
            .as_ref()
            .map(|s| s.total_active)
            .unwrap_or(self.swarm.list.total_active_slots);
        let capacity_slots = self
            .swarm
            .snapshot
            .as_ref()
            .map(|s| s.total_capacity)
            .unwrap_or(self.swarm.list.total_capacity_slots)
            .max(15);
        let online_profiles = self
            .swarm
            .list
            .profiles
            .iter()
            .filter(|p| p.online)
            .count()
            .max(1);
        let slot_text = if online_profiles > 1 {
            format!("{active_slots}/{capacity_slots} · {online_profiles} acc")
        } else {
            format!("{active_slots}/{capacity_slots}")
        };
        let slot_color = if active_slots >= capacity_slots {
            danger
        } else if active_slots > 0 {
            accent
        } else {
            text_secondary
        };

        let is_stopped = self
            .swarm
            .snapshot
            .as_ref()
            .is_some_and(|s| s.plan.stopped);
        let has_selected = self.swarm.selected_swarm_id.is_some();

        let mut header_actions = row![
            button(container(Icon::Refresh.view(14.5, text_secondary)).center(Fill))
                .on_press(Message::RefreshSwarm)
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(28.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_secondary, 8.0)),
        ]
        .spacing(4)
        .align_y(Alignment::Center);

        if has_selected && !is_stopped {
            header_actions = header_actions.push(
                button(
                    text(if self.swarm.stopping { "..." } else { "Stop" })
                        .size(11.5)
                        .font(font_medium())
                        .color(danger),
                )
                .on_press_maybe((!self.swarm.stopping).then_some(Message::StopActiveSwarm))
                .padding([4, 8])
                .style(move |_, status| ghost_btn_style(status, bg_hover, danger, 8.0)),
            );
        }

        header_actions = header_actions.push(
            button(container(Icon::Close.view(15.0, text_secondary)).center(Fill))
                .on_press(Message::CloseSwarmPanel)
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(28.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_secondary, 8.0)),
        );

        let header = container(
            row![
                text("Swarm")
                    .size(14.0)
                    .font(font_semibold())
                    .color(text_strong),
                container(
                    text(slot_text)
                        .size(11.0)
                        .font(font_medium())
                        .color(slot_color),
                )
                .padding([3, 8])
                .style(move |_| container::Style {
                    background: Some(Background::Color(bg_chip)),
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    ..container::Style::default()
                }),
                space::horizontal(),
                header_actions,
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([10, 12])
        .width(Fill)
        .style(move |_| container::Style {
            border: Border {
                width: 0.0,
                color: Color::TRANSPARENT,
                radius: 0.0.into(),
            },
            ..container::Style::default()
        });

        let mut root_col = column![header].width(Fill).height(Fill);

        // Swarm selector pills when multiple swarms exist.
        if self.swarm.list.swarms.len() > 1 {
            let mut selector_row = row![].spacing(6).align_y(Alignment::Center);
            for sw in self.swarm.list.swarms.iter().take(6) {
                let selected = self.swarm.selected_swarm_id.as_deref() == Some(sw.swarm_id.as_str());
                let label = if sw.active_count > 0 {
                    format!("{} ({})", sw.swarm_id, sw.active_count)
                } else {
                    sw.swarm_id.clone()
                };
                selector_row = selector_row.push(
                    button(
                        text(label)
                            .size(11.0)
                            .font(font_medium())
                            .color(if selected { accent } else { text_secondary }),
                    )
                    .on_press(Message::SelectSwarm(sw.swarm_id.clone()))
                    .padding([4, 8])
                    .style(move |_, status| {
                        if selected {
                            button::Style {
                                background: Some(Background::Color(accent_soft)),
                                text_color: accent,
                                border: Border {
                                    radius: 10.0.into(),
                                    width: 1.0,
                                    color: accent,
                                },
                                ..button::Style::default()
                            }
                        } else {
                            ghost_btn_style(status, bg_hover, text_secondary, 10.0)
                        }
                    }),
                );
            }
            root_col = root_col.push(
                container(scrollable(selector_row).direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new().width(3).scroller_width(3),
                )))
                .padding([0, 12])
                .width(Fill),
            );
        }

        // Tabs: Overview | Board (#head_seq)
        let is_overview = self.swarm.active_tab == SwarmTab::Overview;
        let is_board = self.swarm.active_tab == SwarmTab::Board;
        let board_label = match &self.swarm.snapshot {
            Some(snap) if snap.head_seq > 0 => format!("Board (#{})", snap.head_seq),
            _ => "Board".to_string(),
        };

        let tabs = container(
            row![
                button(
                    text("Overview")
                        .size(12.0)
                        .font(font_medium())
                        .color(if is_overview { text_primary } else { text_muted }),
                )
                .on_press(Message::SetSwarmTab(SwarmTab::Overview))
                .padding([5, 10])
                .style(move |_, status| {
                    if is_overview {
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
                    text(board_label)
                        .size(12.0)
                        .font(font_medium())
                        .color(if is_board { text_primary } else { text_muted }),
                )
                .on_press(Message::SetSwarmTab(SwarmTab::Board))
                .padding([5, 10])
                .style(move |_, status| {
                    if is_board {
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
            ]
            .spacing(6),
        )
        .padding([4, 12])
        .width(Fill);

        root_col = root_col.push(tabs);

        if let Some(err) = &self.swarm.error {
            root_col = root_col.push(
                container(text(err.as_str()).size(11.5).color(danger))
                    .padding([6, 12])
                    .width(Fill),
            );
        }

        let body: Element<'_, Message> = match &self.swarm.snapshot {
            Some(snap) if is_overview => self.view_swarm_overview(snap),
            Some(snap) => self.view_swarm_board(snap),
            None => self.view_swarm_empty(),
        };

        root_col = root_col.push(container(body).width(Fill).height(Fill));

        let panel = container(root_col)
            .width(Length::Fixed(SWARM_PANEL_WIDTH))
            .height(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_sidebar)),
                border: Border {
                    width: 0.0,
                    color: Color::TRANSPARENT,
                    radius: 0.0.into(),
                },
                ..container::Style::default()
            });

        let divider = container(space::vertical().height(Fill))
            .width(Length::Fixed(1.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(border_subtle)),
                ..container::Style::default()
            });

        let _ = (bg_composer, success);
        Some(row![divider, panel].height(Fill).into())
    }

    fn view_swarm_empty(&self) -> Element<'_, Message> {
        let pal = &self.palette;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let success = pal.success;

        let mut col = column![
            text(if self.swarm.loading {
                "Loading swarm state..."
            } else {
                "No active swarms yet"
            })
            .size(13.0)
            .font(font_medium())
            .color(text_secondary),
            text("Start a swarm via MCP (gemini_remote_run with swarm_id) or connect an external orchestrator via --swarm-hub.")
                .size(11.5)
                .color(text_muted),
        ]
        .spacing(8);

        if !self.swarm.list.profiles.is_empty() {
            let mut prof_col = column![
                text("Account Pools (15 slots / account)")
                    .size(11.5)
                    .font(font_semibold())
                    .color(text_secondary)
            ]
            .spacing(6);
            for p in &self.swarm.list.profiles {
                let dot_color = if p.online { success } else { text_muted };
                prof_col = prof_col.push(
                    row![
                        container(space::horizontal())
                            .width(Length::Fixed(7.0))
                            .height(Length::Fixed(7.0))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(dot_color)),
                                border: Border {
                                    radius: 4.0.into(),
                                    ..Border::default()
                                },
                                ..container::Style::default()
                            }),
                        text(p.profile.as_str()).size(12.0).color(text_secondary),
                        space::horizontal(),
                        text(format!("{}/{}", p.active_slots, p.limit))
                            .size(11.5)
                            .color(text_muted),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );
            }
            col = col.push(
                container(prof_col)
                    .padding(10)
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

        container(col).padding(14).width(Fill).height(Fill).into()
    }

    fn view_swarm_overview<'a>(&'a self, snap: &'a SwarmSnapshot) -> Element<'a, Message> {
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let success = pal.success;
        let danger = pal.danger;

        let mut content = column![].spacing(10).padding([8, 12]).width(Fill);

        // Goal card
        let goal_title = snap
            .plan
            .goal
            .as_ref()
            .map(|g| g.title.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(snap.swarm_id.as_str());
        let goal_line = snap
            .plan
            .goal
            .as_ref()
            .map(|g| g.line.as_str())
            .unwrap_or("");
        let mut goal_col = column![
            text(goal_title)
                .size(13.0)
                .font(font_semibold())
                .color(text_strong)
        ]
        .spacing(4);
        if !goal_line.is_empty() {
            goal_col = goal_col.push(text(goal_line).size(11.5).color(text_secondary));
        }
        if snap.plan.stopped {
            let reason = if snap.plan.stop_reason.is_empty() {
                "Swarm stopped".to_string()
            } else {
                format!("Stopped: {}", snap.plan.stop_reason)
            };
            goal_col = goal_col.push(text(reason).size(11.5).font(font_medium()).color(danger));
        }
        content = content.push(
            container(goal_col)
                .padding(10)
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

        // Profile pools (multi-account slots)
        if !snap.profile_slots.is_empty() {
            let mut pools = row![].spacing(6).align_y(Alignment::Center);
            for slot in snap.profile_slots.values() {
                let dot_color = if slot.online { success } else { text_muted };
                pools = pools.push(
                    container(
                        row![
                            container(space::horizontal())
                                .width(Length::Fixed(6.0))
                                .height(Length::Fixed(6.0))
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(dot_color)),
                                    border: Border {
                                        radius: 3.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                            text(format!("{}: {}/{}", slot.profile, slot.active, slot.limit))
                                .size(11.0)
                                .color(text_secondary),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    )
                    .padding([4, 8])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_chip)),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: border_subtle,
                        },
                        ..container::Style::default()
                    }),
                );
            }
            content = content.push(
                scrollable(pools).direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new().width(3).scroller_width(3),
                )),
            );
        }

        // Threads
        if !snap.plan.threads.is_empty() {
            content = content.push(
                text(format!("Threads ({})", snap.plan.threads.len()))
                    .size(11.5)
                    .font(font_semibold())
                    .color(text_secondary),
            );
            for th in &snap.plan.threads {
                let mut th_col = column![
                    row![
                        text(th.title.as_str())
                            .size(12.0)
                            .font(font_medium())
                            .color(text_primary),
                        space::horizontal(),
                        text(th.state.as_str()).size(10.5).color(accent),
                    ]
                    .align_y(Alignment::Center)
                ]
                .spacing(3);
                if !th.now.is_empty() {
                    th_col = th_col.push(text(th.now.as_str()).size(11.0).color(text_secondary));
                }
                for task_item in th.tasks.iter().take(4) {
                    th_col = th_col.push(
                        text(format!("• {task_item}"))
                            .size(11.0)
                            .color(text_muted),
                    );
                }
                content = content.push(
                    container(th_col)
                        .padding(9)
                        .width(Fill)
                        .style(move |_| container::Style {
                            background: Some(Background::Color(bg_composer)),
                            border: Border {
                                radius: 9.0.into(),
                                width: 1.0,
                                color: border_subtle,
                            },
                            ..container::Style::default()
                        }),
                );
            }
        }

        // Roster
        content = content.push(
            text(format!("Roster ({})", snap.members.len()))
                .size(11.5)
                .font(font_semibold())
                .color(text_secondary),
        );
        if snap.members.is_empty() {
            content = content.push(text("No agents joined yet.").size(11.5).color(text_muted));
        } else {
            for member in &snap.members {
                content = content.push(self.view_swarm_member_row(member));
            }
        }

        // Screenshots
        if !snap.screenshots.is_empty() {
            content = content.push(
                text(format!("Screenshots ({})", snap.screenshots.len()))
                    .size(11.5)
                    .font(font_semibold())
                    .color(text_secondary),
            );
            for shot in snap.screenshots.iter().rev().take(8) {
                let label = if shot.caption.is_empty() {
                    shot.path.clone()
                } else {
                    shot.caption.clone()
                };
                let p = PathBuf::from(&shot.path);
                content = content.push(
                    button(
                        row![
                            Icon::Image.view(13.0, accent),
                            text(format!("#{} {}", shot.seq, label))
                                .size(11.5)
                                .color(text_primary),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::OpenLocalFile(p))
                    .padding([5, 8])
                    .width(Fill)
                    .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 8.0)),
                );
            }
        }

        scrollable(content).width(Fill).height(Fill).into()
    }

    fn view_swarm_member_row<'a>(&'a self, member: &'a SwarmMember) -> Element<'a, Message> {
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

        let dot_color = match member.state.as_str() {
            "working" => success,
            "waiting" => accent,
            "failed" => danger,
            _ => text_muted,
        };

        let meta = format!(
            "{} · [{}] · #{} · wakes:{}",
            member.state,
            if member.profile.is_empty() {
                "default"
            } else {
                member.profile.as_str()
            },
            member.last_post_seq,
            member.wake_count
        );

        let left = column![
            row![
                container(space::horizontal())
                    .width(Length::Fixed(7.0))
                    .height(Length::Fixed(7.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(dot_color)),
                        border: Border {
                            radius: 4.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }),
                text(format!("@{}", member.name))
                    .size(12.0)
                    .font(font_semibold())
                    .color(text_primary),
                if !member.role.is_empty() {
                    text(member.role.as_str()).size(11.0).color(text_secondary)
                } else {
                    text("").size(11.0).color(text_muted)
                },
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            text(meta).size(10.5).color(text_muted),
        ]
        .spacing(2);

        let mut row_el = row![left, space::horizontal()].align_y(Alignment::Center);
        if !member.conversation_id.is_empty() {
            let cid = member.conversation_id.clone();
            let title = format!("@{}", member.name);
            row_el = row_el.push(
                button(text("Open").size(11.0).font(font_medium()).color(accent))
                    .on_press(Message::SelectConversation(cid, title))
                    .padding([3, 8])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 7.0)),
            );
        }

        container(row_el)
            .padding([7, 9])
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_composer)),
                border: Border {
                    radius: 9.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..container::Style::default()
            })
            .into()
    }

    fn view_swarm_board<'a>(&'a self, snap: &'a SwarmSnapshot) -> Element<'a, Message> {
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;

        // Channel filter pills
        let mut ch_row = row![].spacing(5).align_y(Alignment::Center);
        let all_selected = self.swarm.channel_filter.is_none();
        ch_row = ch_row.push(
            button(
                text("All")
                    .size(11.0)
                    .font(font_medium())
                    .color(if all_selected { accent } else { text_secondary }),
            )
            .on_press(Message::SetSwarmChannelFilter(None))
            .padding([3, 8])
            .style(move |_, status| {
                if all_selected {
                    button::Style {
                        background: Some(Background::Color(accent_soft)),
                        text_color: accent,
                        border: Border {
                            radius: 9.0.into(),
                            width: 1.0,
                            color: accent,
                        },
                        ..button::Style::default()
                    }
                } else {
                    ghost_btn_style(status, bg_hover, text_secondary, 9.0)
                }
            }),
        );
        for ch in &snap.channels {
            let selected = self.swarm.channel_filter.as_deref() == Some(ch.as_str());
            ch_row = ch_row.push(
                button(
                    text(format!("#{ch}"))
                        .size(11.0)
                        .font(font_medium())
                        .color(if selected { accent } else { text_secondary }),
                )
                .on_press(Message::SetSwarmChannelFilter(Some(ch.clone())))
                .padding([3, 8])
                .style(move |_, status| {
                    if selected {
                        button::Style {
                            background: Some(Background::Color(accent_soft)),
                            text_color: accent,
                            border: Border {
                                radius: 9.0.into(),
                                width: 1.0,
                                color: accent,
                            },
                            ..button::Style::default()
                        }
                    } else {
                        ghost_btn_style(status, bg_hover, text_secondary, 9.0)
                    }
                }),
            );
        }

        let mut feed = column![].spacing(7).padding([6, 12]).width(Fill);
        let mut shown = 0usize;
        for msg in snap.messages.iter().rev().take(120).rev() {
            if let Some(filter) = &self.swarm.channel_filter
                && msg.channel != *filter
            {
                continue;
            }
            shown += 1;
            feed = feed.push(self.view_swarm_board_msg(msg));
        }
        if shown == 0 {
            feed = feed.push(text("No board messages yet.").size(11.5).color(text_muted));
        }

        let post_channel = self.swarm.active_channel_for_post();
        let placeholder = format!("Post to #{post_channel} (use @agent to mention)...");
        let can_send = !self.swarm.posting && !self.swarm.post_draft.trim().is_empty();

        let composer = container(
            row![
                text_input(&placeholder, &self.swarm.post_draft)
                    .on_input(Message::SwarmPostDraftChanged)
                    .on_submit(Message::SubmitSwarmPost)
                    .size(12.0)
                    .padding([7, 9])
                    .width(Fill),
                button(
                    text(if self.swarm.posting { "..." } else { "Send" })
                        .size(11.5)
                        .font(font_medium())
                        .color(if can_send { accent } else { text_muted }),
                )
                .on_press_maybe(can_send.then_some(Message::SubmitSwarmPost))
                .padding([7, 10])
                .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 8.0)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([8, 10])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_composer)),
            border: Border {
                width: 1.0,
                color: border_subtle,
                radius: 0.0.into(),
            },
            ..container::Style::default()
        });

        let _ = text_primary;
        column![
            container(scrollable(ch_row).direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(3).scroller_width(3),
            )))
            .padding([4, 12])
            .width(Fill),
            scrollable(feed).width(Fill).height(Fill),
            composer,
        ]
        .width(Fill)
        .height(Fill)
        .into()
    }

    fn view_swarm_board_msg<'a>(&'a self, msg: &'a SwarmBoardMessage) -> Element<'a, Message> {
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;

        let profile_tag = if msg.profile.is_empty() {
            String::new()
        } else {
            format!(" [{}]", msg.profile)
        };
        let header = row![
            text(format!("#{}", msg.seq))
                .size(10.5)
                .font(font_medium())
                .color(accent),
            text(format!("@{}{}", msg.author, profile_tag))
                .size(11.5)
                .font(font_semibold())
                .color(text_primary),
            text(format!("#{}", msg.channel))
                .size(10.5)
                .color(text_muted),
            space::horizontal(),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let mut card = column![
            header,
            text(msg.text.as_str()).size(11.5).color(text_secondary),
        ]
        .spacing(4);

        if !msg.mentions.is_empty() {
            let mentions = msg
                .mentions
                .iter()
                .map(|m| format!("@{m}"))
                .collect::<Vec<_>>()
                .join(" ");
            card = card.push(text(mentions).size(10.5).color(accent));
        }

        container(card)
            .padding([7, 9])
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_composer)),
                border: Border {
                    radius: 8.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                ..container::Style::default()
            })
            .into()
    }
}
