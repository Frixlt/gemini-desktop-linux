use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use iced::widget::{
    button, canvas, column, container, image, mouse_area, row, scrollable, slider, space, stack,
    text, text_input,
};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Fill, Length, Rectangle, Renderer,
    Shadow, Theme, Vector,
};

use crate::icons::Icon;
use crate::ipc_swarm::{
    SwarmBoardMessage, SwarmListResponse, SwarmMember, SwarmScreenshotRef, SwarmSnapshot,
};
use crate::markdown_view::{self, CopyTarget, ParsedMarkdown, RenderContext};
use crate::swarm_viz::{
    RosterBeeCanvas, SwarmHiveCanvas, SwarmTimelineCanvas, build_demo_snapshot,
    compute_member_lifecycles, find_coordinator_idx, is_lead_member, profile_color, state_color,
};
use crate::theme::{font_medium, font_semibold};
use crate::{App, Message, ghost_btn_style};

pub const SWARM_PANEL_WIDTH: f32 = 420.0;
pub const SWARM_BOARD_SCROLL_ID: &str = "swarm_board_scroll";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SwarmTab {
    #[default]
    Hive,
    Overview,
    Board,
}

#[derive(Default)]
pub struct SwarmPanelState {
    pub open: bool,
    pub active_tab: SwarmTab,
    pub demo_mode: bool,
    pub hive_show_all: bool,
    pub anim_phase: f32,
    pub replay_active: bool,
    pub replay_playing: bool,
    pub replay_cursor: f32,
    pub exporting_video: bool,
    pub last_export_path: Option<PathBuf>,
    pub known_swarms: HashSet<String>,
    pub known_msg_seqs: HashMap<String, HashSet<usize>>,
    pub msg_flight_starts: HashMap<String, HashMap<usize, f32>>,
    pub prev_member_states: HashMap<String, HashMap<String, String>>,
    pub wake_bursts: HashMap<String, HashMap<String, f32>>,
    pub parsed_board_md: HashMap<(String, usize), (String, ParsedMarkdown)>,
    pub loading: bool,
    pub posting: bool,
    pub stopping: bool,
    pub error: Option<String>,
    pub list: SwarmListResponse,
    pub selected_swarm_id: Option<String>,
    pub snapshot: Option<SwarmSnapshot>,
    pub channel_filter: Option<String>,
    pub board_scroll_paused: bool,
    pub post_draft: String,
    pub delete_confirm_swarm_id: Option<String>,
    pub delete_confirm_chat_count: usize,
    pub delete_confirm_include_chats: bool,
    pub deleting_swarm: bool,
}

impl SwarmPanelState {
    pub fn active_channel_for_post(&self) -> String {
        self.channel_filter
            .clone()
            .filter(|c| !c.trim().is_empty())
            .unwrap_or_else(|| "main".to_string())
    }

    pub fn active_max_seq(&self) -> f32 {
        if self.demo_mode {
            return 9.0;
        }
        self.snapshot
            .as_ref()
            .map(|s| {
                s.head_seq
                    .max(s.messages.last().map(|m| m.seq).unwrap_or(1))
                    .max(1) as f32
            })
            .unwrap_or(1.0)
    }

    pub fn parsed_board_markdown(&self, seq: usize) -> Option<&ParsedMarkdown> {
        let sid = if self.demo_mode {
            "demo-hive"
        } else {
            self.snapshot.as_ref()?.swarm_id.as_str()
        };
        self.parsed_board_md
            .get(&(sid.to_string(), seq))
            .map(|(_, parsed)| parsed)
    }

    pub fn ensure_demo_markdown(&mut self) {
        let snap = build_demo_snapshot(0.0);
        for msg in &snap.messages {
            let key = (snap.swarm_id.clone(), msg.seq);
            let needs_parse = self
                .parsed_board_md
                .get(&key)
                .is_none_or(|(raw, _)| raw != &msg.text);
            if needs_parse {
                let parsed = ParsedMarkdown::parse(&msg.text);
                self.parsed_board_md.insert(key, (msg.text.clone(), parsed));
            }
        }
    }

    /// Track new messages (launching 1 one-shot carrier bee flight per new seq) and wake transitions.
    pub fn ingest_snapshot_events(&mut self, snap: &SwarmSnapshot) {
        let sid = snap.swarm_id.clone();
        let first_seen = self.known_swarms.insert(sid.clone());
        let seen_seqs = self.known_msg_seqs.entry(sid.clone()).or_default();
        let flights = self.msg_flight_starts.entry(sid.clone()).or_default();
        let prev_states = self.prev_member_states.entry(sid.clone()).or_default();
        let bursts = self.wake_bursts.entry(sid.clone()).or_default();

        for msg in &snap.messages {
            if seen_seqs.insert(msg.seq) && !first_seen {
                flights.insert(msg.seq, self.anim_phase);
            }
            let md_key = (sid.clone(), msg.seq);
            let needs_parse = self
                .parsed_board_md
                .get(&md_key)
                .is_none_or(|(raw, _)| raw != &msg.text);
            if needs_parse {
                let parsed = ParsedMarkdown::parse(&msg.text);
                self.parsed_board_md
                    .insert(md_key, (msg.text.clone(), parsed));
            }
        }
        for m in &snap.members {
            let key = m.name.to_lowercase();
            let was_working = prev_states.get(&key).is_some_and(|st| st == "working");
            if !first_seen && !was_working && m.state == "working" {
                bursts.insert(key.clone(), self.anim_phase);
            }
            prev_states.insert(key, m.state.clone());
        }
    }
}

impl App {
    /// Right-hand Swarm monitoring, animated Bee Hive visualization & peer-to-peer control panel.
    pub(crate) fn view_swarm_panel(&self) -> Option<Element<'_, Message>> {
        if !self.swarm.open {
            return None;
        }
        let pal = &self.palette;
        let bg_sidebar = pal.bg_sidebar;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let accent_soft = pal.accent_soft;
        let danger = pal.danger;
        let honey_gold = Color::from_rgb8(0xF5, 0xB8, 0x2E);
        let honey_soft = Color::from_rgba8(0xF5, 0xB8, 0x2E, 0.16);

        let demo_snap = self
            .swarm
            .demo_mode
            .then(|| build_demo_snapshot(self.swarm.anim_phase));
        let active_snap: Option<&SwarmSnapshot> = if let Some(ref ds) = demo_snap {
            Some(ds)
        } else {
            self.swarm.snapshot.as_ref()
        };

        let active_slots = active_snap
            .map(|s| s.total_active)
            .unwrap_or(self.swarm.list.total_active_slots);
        let capacity_slots = active_snap
            .map(|s| s.total_capacity)
            .unwrap_or(self.swarm.list.total_capacity_slots)
            .max(15);
        let online_profiles = if self.swarm.demo_mode {
            4
        } else {
            self.swarm
                .list
                .profiles
                .iter()
                .filter(|p| p.online)
                .count()
                .max(1)
        };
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

        let is_stopped = active_snap.is_some_and(|s| s.plan.stopped);
        let has_selected = !self.swarm.demo_mode && self.swarm.selected_swarm_id.is_some();
        let demo_on = self.swarm.demo_mode;

        let mut header_actions = row![
            button(
                text(if demo_on { "Demo ✓" } else { "Demo" })
                    .size(11.0)
                    .font(font_medium())
                    .color(if demo_on { honey_gold } else { text_secondary }),
            )
            .on_press(Message::ToggleSwarmDemo)
            .padding([4, 8])
            .style(move |_, status| {
                if demo_on {
                    button::Style {
                        background: Some(Background::Color(honey_soft)),
                        text_color: honey_gold,
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: honey_gold,
                        },
                        ..button::Style::default()
                    }
                } else {
                    ghost_btn_style(status, bg_hover, text_secondary, 8.0)
                }
            }),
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

        if let Some(selected_sid) = self.swarm.selected_swarm_id.clone().filter(|_| has_selected) {
            header_actions = header_actions.push(
                button(
                    container(Icon::Trash.view(14.0, Color { a: 0.85, ..danger })).center(Fill),
                )
                .on_press(Message::OpenDeleteSwarmConfirm(selected_sid))
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(28.0))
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

        // Swarm selector pills when multiple live swarms exist.
        if !self.swarm.demo_mode && self.swarm.list.swarms.len() > 1 {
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

        // Tabs: Hive | Overview | Board (#head_seq)
        let is_hive = self.swarm.active_tab == SwarmTab::Hive;
        let is_overview = self.swarm.active_tab == SwarmTab::Overview;
        let is_board = self.swarm.active_tab == SwarmTab::Board;
        let board_label = match active_snap {
            Some(snap) if snap.head_seq > 0 => format!("Board (#{})", snap.head_seq),
            _ => "Board".to_string(),
        };

        let make_tab = |label: String, active: bool, tab: SwarmTab| {
            button(
                text(label)
                    .size(12.0)
                    .font(font_medium())
                    .color(if active { text_primary } else { text_muted }),
            )
            .on_press(Message::SetSwarmTab(tab))
            .padding([5, 10])
            .style(move |_, status| {
                if active {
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
            })
        };

        let tabs = container(
            row![
                make_tab("Hive".to_string(), is_hive, SwarmTab::Hive),
                make_tab("Overview".to_string(), is_overview, SwarmTab::Overview),
                make_tab(board_label, is_board, SwarmTab::Board),
            ]
            .spacing(6),
        )
        .padding([4, 12])
        .width(Fill);

        root_col = root_col.push(tabs);

        if !self.swarm.demo_mode
            && let Some(err) = &self.swarm.error
        {
            root_col = root_col.push(
                container(text(err.as_str()).size(11.5).color(danger))
                    .padding([6, 12])
                    .width(Fill),
            );
        }

        let body: Element<'_, Message> = if let Some(ds) = demo_snap {
            match self.swarm.active_tab {
                SwarmTab::Hive => self.view_swarm_hive_owned(ds),
                SwarmTab::Overview => self.view_swarm_overview_owned(ds),
                SwarmTab::Board => self.view_swarm_board_owned(ds),
            }
        } else {
            match (&self.swarm.snapshot, self.swarm.active_tab) {
                (snap, SwarmTab::Hive) => self.view_swarm_hive(snap.as_ref()),
                (Some(snap), SwarmTab::Overview) => self.view_swarm_overview(snap),
                (Some(snap), SwarmTab::Board) => self.view_swarm_board(snap),
                (None, _) => self.view_swarm_empty(),
            }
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

        Some(row![divider, panel].height(Fill).into())
    }

    fn view_swarm_hive<'a>(&'a self, snap: Option<&'a SwarmSnapshot>) -> Element<'a, Message> {
        let pal = &self.palette;
        let bg_sidebar = pal.bg_sidebar;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let success = pal.success;
        let danger = pal.danger;

        let flight_starts = snap.and_then(|s| self.swarm.msg_flight_starts.get(&s.swarm_id));
        let wake_bursts = snap.and_then(|s| self.swarm.wake_bursts.get(&s.swarm_id));
        let replay_cursor = self.swarm.replay_active.then_some(self.swarm.replay_cursor);

        let hive_canvas = container(
            canvas(SwarmHiveCanvas {
                snap,
                phase: self.swarm.anim_phase,
                flight_starts,
                wake_bursts,
                replay_cursor,
                bg: bg_sidebar,
                bg_card: bg_composer,
                border: border_subtle,
                text_primary,
                text_muted,
                accent,
                success,
                danger,
                compact: false,
                show_all_members: self.swarm.hive_show_all,
            })
            .width(Fill)
            .height(Length::Fixed(288.0)),
        )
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

        let mut content = column![hive_canvas].spacing(10).padding([8, 12]).width(Fill);

        // Replay/Export bar + Metrics + profile legend strip
        if let Some(s) = snap {
            let max_seq = s
                .head_seq
                .max(s.messages.last().map(|m| m.seq).unwrap_or(1))
                .max(1) as f32;
            content = content.push(self.view_swarm_replay_bar(max_seq));

            let working_n = s.members.iter().filter(|m| m.state == "working").count();
            let total_wakes: usize = s.members.iter().map(|m| m.wake_count).sum();
            let stats_row = row![
                self.swarm_stat_pill("Agents", format!("{}/{}", working_n, s.members.len()), success),
                self.swarm_stat_pill("Msgs", format!("#{}", s.head_seq), accent),
                self.swarm_stat_pill("Wakes", total_wakes.to_string(), Color::from_rgb8(0xF5, 0xB8, 0x2E)),
            ]
            .spacing(6)
            .width(Fill);
            content = content.push(stats_row);

            // Profile color legend
            if !s.profile_slots.is_empty() {
                let mut legend = row![].spacing(8).align_y(Alignment::Center);
                for slot in s.profile_slots.values() {
                    let pcol = profile_color(&slot.profile);
                    legend = legend.push(
                        row![
                            container(space::horizontal())
                                .width(Length::Fixed(8.0))
                                .height(Length::Fixed(8.0))
                                .style(move |_| container::Style {
                                    background: Some(Background::Color(pcol)),
                                    border: Border {
                                        radius: 4.0.into(),
                                        ..Border::default()
                                    },
                                    ..container::Style::default()
                                }),
                            text(format!("{} ({}/{})", slot.profile, slot.active, slot.limit))
                                .size(10.5)
                                .color(text_secondary),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    );
                }
                content = content.push(
                    scrollable(legend).direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(3).scroller_width(3),
                    )),
                );
            }

            // Swimlane Activity Timeline
            let timeline_h = (32.0 + (s.members.len().max(1) as f32) * 26.0).clamp(84.0, 220.0);
            content = content.push(
                text("Activity Timeline (● post  ◆ @mention)")
                    .size(11.0)
                    .font(font_semibold())
                    .color(text_secondary),
            );
            content = content.push(
                container(
                    canvas(SwarmTimelineCanvas {
                        snap: s,
                        phase: self.swarm.anim_phase,
                        replay_cursor,
                        bg_card: bg_composer,
                        border: border_subtle,
                        text_primary,
                        text_muted,
                        accent,
                        success,
                        danger,
                    })
                    .width(Fill)
                    .height(Length::Fixed(timeline_h)),
                )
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
        } else {
            content = content.push(
                container(
                    column![
                        text("Hive idle — click Demo above to preview animated multi-account bees")
                            .size(11.5)
                            .color(text_secondary),
                        text("Or start a live swarm via gemini_remote_run(swarm_id=..., profile=\"1,3,4\").")
                            .size(11.0)
                            .color(text_muted),
                    ]
                    .spacing(4),
                )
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

        scrollable(content).width(Fill).height(Fill).into()
    }

    /// Owned-snapshot wrappers for Demo mode so we can render the exact same widgets without borrowing self.
    fn view_swarm_hive_owned(&self, snap: SwarmSnapshot) -> Element<'_, Message> {
        let pal = &self.palette;
        let bg_sidebar = pal.bg_sidebar;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let success = pal.success;
        let danger = pal.danger;

        let working_n = snap.members.iter().filter(|m| m.state == "working").count();
        let total_wakes: usize = snap.members.iter().map(|m| m.wake_count).sum();
        let timeline_h = (32.0 + (snap.members.len().max(1) as f32) * 26.0).clamp(84.0, 220.0);

        let replay_cursor = self.swarm.replay_active.then_some(self.swarm.replay_cursor);
        let max_seq = snap.head_seq.max(1) as f32;
        let hive_snap = snap.clone();
        let hive_canvas = container(
            canvas(OwnedSwarmHiveCanvas {
                snap: hive_snap,
                phase: self.swarm.anim_phase,
                replay_cursor,
                bg: bg_sidebar,
                bg_card: bg_composer,
                border: border_subtle,
                text_primary,
                text_muted,
                accent,
                success,
                danger,
                compact: false,
            })
            .width(Fill)
            .height(Length::Fixed(288.0)),
        )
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

        let replay_bar = self.view_swarm_replay_bar(max_seq);

        let stats_row = row![
            self.swarm_stat_pill("Agents", format!("{}/{}", working_n, snap.members.len()), success),
            self.swarm_stat_pill("Msgs", format!("#{}", snap.head_seq), accent),
            self.swarm_stat_pill("Wakes", total_wakes.to_string(), Color::from_rgb8(0xF5, 0xB8, 0x2E)),
        ]
        .spacing(6)
        .width(Fill);

        let mut legend = row![].spacing(8).align_y(Alignment::Center);
        for slot in snap.profile_slots.values() {
            let pcol = profile_color(&slot.profile);
            legend = legend.push(
                row![
                    container(space::horizontal())
                        .width(Length::Fixed(8.0))
                        .height(Length::Fixed(8.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(pcol)),
                            border: Border {
                                radius: 4.0.into(),
                                ..Border::default()
                            },
                            ..container::Style::default()
                        }),
                    text(format!("{} ({}/{})", slot.profile, slot.active, slot.limit))
                        .size(10.5)
                        .color(text_secondary),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            );
        }

        let timeline_canvas = container(
            canvas(OwnedSwarmTimelineCanvas {
                snap,
                phase: self.swarm.anim_phase,
                replay_cursor,
                bg_card: bg_composer,
                border: border_subtle,
                text_primary,
                text_muted,
                accent,
                success,
                danger,
            })
            .width(Fill)
            .height(Length::Fixed(timeline_h)),
        )
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_composer)),
            border: Border {
                radius: 10.0.into(),
                width: 1.0,
                color: border_subtle,
            },
            ..container::Style::default()
        });

        let content = column![
            hive_canvas,
            replay_bar,
            stats_row,
            scrollable(legend).direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(3).scroller_width(3),
            )),
            text("Activity Timeline (● post  ◆ @mention)")
                .size(11.0)
                .font(font_semibold())
                .color(text_secondary),
            timeline_canvas,
        ]
        .spacing(10)
        .padding([8, 12])
        .width(Fill);

        scrollable(content).width(Fill).height(Fill).into()
    }

    fn view_swarm_overview_owned(&self, snap: SwarmSnapshot) -> Element<'_, Message> {
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let success = pal.success;
        let danger = pal.danger;

        let mut content = column![].spacing(10).padding([8, 12]).width(Fill);
        let title = snap
            .plan
            .goal
            .as_ref()
            .map(|g| g.title.clone())
            .unwrap_or_else(|| snap.swarm_id.clone());
        let line = snap
            .plan
            .goal
            .as_ref()
            .map(|g| g.line.clone())
            .unwrap_or_default();

        content = content.push(
            container(
                column![
                    text(title).size(13.0).font(font_semibold()).color(text_strong),
                    text(line).size(11.5).color(text_secondary),
                ]
                .spacing(4),
            )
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

        content = content.push(
            text(format!("Roster ({})", snap.members.len()))
                .size(11.5)
                .font(font_semibold())
                .color(text_secondary),
        );
        for m in snap.members {
            let scol = state_color(&m.state, accent, success, danger, text_muted);
            let pcol = profile_color(&m.profile);
            content = content.push(
                container(
                    row![
                        container(space::horizontal())
                            .width(Length::Fixed(7.0))
                            .height(Length::Fixed(7.0))
                            .style(move |_| container::Style {
                                background: Some(Background::Color(scol)),
                                border: Border {
                                    radius: 4.0.into(),
                                    ..Border::default()
                                },
                                ..container::Style::default()
                            }),
                        text(format!("@{}", m.name))
                            .size(12.0)
                            .font(font_semibold())
                            .color(text_primary),
                        text(m.role).size(11.0).color(text_secondary),
                        space::horizontal(),
                        text(format!("[{}]", m.profile)).size(10.5).color(pcol),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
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
                }),
            );
        }

        scrollable(content).width(Fill).height(Fill).into()
    }

    fn view_swarm_board_owned(&self, snap: SwarmSnapshot) -> Element<'_, Message> {
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;

        let mut feed = column![].spacing(7).padding([8, 12]).width(Fill);
        for msg in snap.messages {
            let pcol = profile_color(&msg.profile);
            let mentions = msg
                .mentions
                .iter()
                .map(|m| format!("@{m}"))
                .collect::<Vec<_>>()
                .join(" ");
            let body_el: Element<'_, Message> =
                if let Some(parsed) = self.swarm.parsed_board_markdown(msg.seq) {
                    markdown_view::view(
                        parsed,
                        self.palette.markdown_settings_compact(),
                        &self.palette,
                        self.locale,
                        RenderContext {
                            message_idx: msg.seq,
                            copy_target: CopyTarget::SwarmBoard(msg.seq),
                            generated_images: &[],
                            artifacts: &[],
                            artifact_metas: &[],
                            image_cache: &self.library_image_cache,
                            failed_images: &self.failed_image_keys,
                            inflight_images: &self.inflight_image_keys,
                            loading_phase: self.loading_phase,
                        },
                    )
                } else {
                    text(msg.text).size(11.5).color(text_secondary).into()
                };
            let mut card = column![
                row![
                    text(format!("#{}", msg.seq))
                        .size(10.5)
                        .font(font_medium())
                        .color(accent),
                    text(format!("@{}", msg.author))
                        .size(11.5)
                        .font(font_semibold())
                        .color(text_primary),
                    text(format!("[{}]", msg.profile)).size(10.5).color(pcol),
                    text(format!("#{}", msg.channel))
                        .size(10.5)
                        .color(text_muted),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                body_el,
            ]
            .spacing(5);
            if !mentions.is_empty() {
                card = card.push(text(mentions).size(10.5).color(accent));
            }
            feed = feed.push(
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
                    }),
            );
        }

        scrollable(feed).width(Fill).height(Fill).into()
    }

    fn view_swarm_replay_bar(&self, max_seq: f32) -> Element<'_, Message> {
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let honey = Color::from_rgb8(0xF5, 0xB8, 0x2E);
        let honey_soft = Color::from_rgba8(0xF5, 0xB8, 0x2E, 0.16);

        let play_label = if !self.swarm.replay_active {
            "▶ Replay"
        } else if self.swarm.replay_playing {
            "⏸ Pause"
        } else {
            "▶ Play"
        };
        let replay_on = self.swarm.replay_active;
        let exporting = self.swarm.exporting_video;

        let mut controls = row![
            button(
                text(play_label)
                    .size(11.0)
                    .font(font_medium())
                    .color(if replay_on { honey } else { text_secondary }),
            )
            .on_press(Message::ToggleSwarmReplay)
            .padding([4, 8])
            .style(move |_, status| {
                if replay_on {
                    button::Style {
                        background: Some(Background::Color(honey_soft)),
                        text_color: honey,
                        border: Border {
                            radius: 7.0.into(),
                            width: 1.0,
                            color: honey,
                        },
                        ..button::Style::default()
                    }
                } else {
                    ghost_btn_style(status, bg_hover, text_secondary, 7.0)
                }
            }),
        ]
        .spacing(5)
        .align_y(Alignment::Center);

        if self.swarm.replay_active {
            controls = controls.push(
                button(text("Live").size(10.5).font(font_medium()).color(accent))
                    .on_press(Message::ExitSwarmReplay)
                    .padding([4, 7])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 7.0)),
            );
        }

        let total_members = if self.swarm.demo_mode {
            5
        } else {
            self.swarm.snapshot.as_ref().map(|s| s.members.len()).unwrap_or(0)
        };
        if total_members > 14 {
            let show_all = self.swarm.hive_show_all;
            let lbl = if show_all {
                format!("All {total_members}")
            } else {
                format!("Focus 14/{total_members}")
            };
            controls = controls.push(
                button(
                    text(lbl)
                        .size(10.5)
                        .font(font_medium())
                        .color(if show_all { text_secondary } else { accent }),
                )
                .on_press(Message::ToggleSwarmHiveShowAll)
                .padding([4, 7])
                .style(move |_, status| {
                    ghost_btn_style(
                        status,
                        bg_hover,
                        if show_all { text_secondary } else { accent },
                        7.0,
                    )
                }),
            );
        }

        controls = controls.push(space::horizontal());

        if let Some(ref p) = self.swarm.last_export_path {
            controls = controls.push(
                button(text("Open MP4").size(10.5).font(font_medium()).color(accent))
                    .on_press(Message::OpenLocalFile(p.clone()))
                    .padding([4, 7])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 7.0)),
            );
        }

        controls = controls.push(
            button(
                text(if exporting { "Exporting..." } else { "Export MP4" })
                    .size(11.0)
                    .font(font_medium())
                    .color(if exporting { text_muted } else { honey }),
            )
            .on_press_maybe((!exporting).then_some(Message::ExportSwarmVideo))
            .padding([4, 8])
            .style(move |_, status| ghost_btn_style(status, bg_hover, honey, 7.0)),
        );

        let mut bar_col = column![controls].spacing(6).width(Fill);
        if self.swarm.replay_active {
            let max_end = (max_seq + 0.8).max(1.0);
            let cur = self.swarm.replay_cursor.clamp(0.0, max_end);
            let seq_now = (cur.ceil() as usize).min(max_seq as usize);
            bar_col = bar_col.push(
                row![
                    slider(0.0..=max_end, cur, Message::SeekSwarmReplay)
                        .step(0.05_f32)
                        .width(Fill),
                    text(format!("#{seq_now}/#{}", max_seq as usize))
                        .size(10.5)
                        .color(honey),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }

        container(bar_col)
            .padding([6, 8])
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

    fn swarm_stat_pill<'a>(
        &'a self,
        label: &'a str,
        value: String,
        val_color: Color,
    ) -> Element<'a, Message> {
        let bg_composer = self.palette.bg_composer;
        let border_subtle = self.palette.border_subtle;
        let text_muted = self.palette.text_muted;
        container(
            column![
                text(label).size(10.0).color(text_muted),
                text(value).size(13.0).font(font_semibold()).color(val_color),
            ]
            .spacing(2)
            .align_x(Alignment::Center),
        )
        .padding([6, 8])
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
            text("Start a swarm via MCP (gemini_remote_run with swarm_id) or click Demo above to preview the animated Bee Hive.")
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
        let bg_sidebar = pal.bg_sidebar;
        let bg_composer = pal.bg_composer;
        let bg_chip = pal.bg_chip;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let success = pal.success;
        let danger = pal.danger;

        let mut content = column![].spacing(10).padding([8, 12]).width(Fill);

        // Compact live Bee Hive preview right at the top of Overview
        let flight_starts = self.swarm.msg_flight_starts.get(&snap.swarm_id);
        let wake_bursts = self.swarm.wake_bursts.get(&snap.swarm_id);
        let replay_cursor = self.swarm.replay_active.then_some(self.swarm.replay_cursor);
        content = content.push(
            container(
                canvas(SwarmHiveCanvas {
                    snap: Some(snap),
                    phase: self.swarm.anim_phase,
                    flight_starts,
                    wake_bursts,
                    replay_cursor,
                    bg: bg_sidebar,
                    bg_card: bg_composer,
                    border: border_subtle,
                    text_primary,
                    text_muted,
                    accent,
                    success,
                    danger,
                    compact: true,
                    show_all_members: false,
                })
                .width(Fill)
                .height(Length::Fixed(158.0)),
            )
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
                let dot_color = if slot.online {
                    profile_color(&slot.profile)
                } else {
                    text_muted
                };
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

        // Roster sorted by command hierarchy & live activity:
        // 0: Primary Boss/Coordinator (pinned at top), 1: Sub-Leads, 2: Working, 3: Sleeping, 4: Withered
        let lifecycles = compute_member_lifecycles(snap, None);
        let boss_idx = find_coordinator_idx(snap);
        let mut sorted_indices: Vec<usize> = (0..snap.members.len()).collect();
        sorted_indices.sort_by(|&a, &b| {
            let ma = &snap.members[a];
            let mb = &snap.members[b];
            let la = lifecycles[a];
            let lb = lifecycles[b];
            let tier = |idx: usize, m: &SwarmMember, vit: f32| -> u8 {
                if Some(idx) == boss_idx {
                    0
                } else if m.state == "failed" || m.state == "error" || (m.state != "working" && vit < 0.35) {
                    4
                } else if is_lead_member(m) {
                    1
                } else if m.state == "working" {
                    2
                } else {
                    3
                }
            };
            tier(a, ma, la.vitality)
                .cmp(&tier(b, mb, lb.vitality))
                .then_with(|| lb.vitality.total_cmp(&la.vitality))
                .then_with(|| lb.last_seen_seq.cmp(&la.last_seen_seq))
                .then_with(|| mb.wake_count.cmp(&ma.wake_count))
                .then_with(|| ma.name.cmp(&mb.name))
        });

        content = content.push(
            text(format!("Roster ({})", snap.members.len()))
                .size(11.5)
                .font(font_semibold())
                .color(text_secondary),
        );
        if snap.members.is_empty() {
            content = content.push(text("No agents joined yet.").size(11.5).color(text_muted));
        } else {
            // If this swarm has no explicit coordinator/lead member, show the external HIVE orchestrator Boss card on top
            if boss_idx.is_none() {
                let any_working = snap.members.iter().any(|m| m.state == "working");
                content = content.push(self.view_virtual_hive_boss_row(any_working, snap.head_seq));
            }
            for (rank, idx) in sorted_indices.into_iter().enumerate() {
                let member = &snap.members[idx];
                let vit = lifecycles[idx].vitality;
                let is_boss = Some(idx) == boss_idx;
                let is_lead = !is_boss && is_lead_member(member);
                content = content.push(self.view_swarm_member_row(member, vit, rank as f32, is_boss, is_lead));
            }
        }

        // Screenshots with inline thumbnails when file exists locally
        if !snap.screenshots.is_empty() {
            content = content.push(
                text(format!("Screenshots ({})", snap.screenshots.len()))
                    .size(11.5)
                    .font(font_semibold())
                    .color(text_secondary),
            );
            for shot in snap.screenshots.iter().rev().take(8) {
                content = content.push(self.view_swarm_screenshot_card(shot));
            }
        }

        scrollable(content).width(Fill).height(Fill).into()
    }

    fn view_swarm_screenshot_card<'a>(
        &'a self,
        shot: &'a SwarmScreenshotRef,
    ) -> Element<'a, Message> {
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;

        let label = if shot.caption.is_empty() {
            shot.path.clone()
        } else {
            shot.caption.clone()
        };
        let p = PathBuf::from(&shot.path);
        let exists = !shot.path.is_empty() && Path::new(&shot.path).is_file();

        let mut card_col = column![].spacing(5);
        if exists {
            let handle = image::Handle::from_path(&p);
            card_col = card_col.push(
                container(
                    image(handle)
                        .width(Fill)
                        .height(Length::Fixed(132.0))
                        .content_fit(ContentFit::Cover),
                )
                .width(Fill)
                .style(move |_| container::Style {
                    border: Border {
                        radius: 7.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    ..container::Style::default()
                }),
            );
        }

        let author_tag = if shot.author.is_empty() {
            String::new()
        } else {
            format!(" · @{}", shot.author)
        };
        card_col = card_col.push(
            row![
                Icon::Image.view(13.0, accent),
                text(format!("#{}{author_tag}  {label}", shot.seq))
                    .size(11.0)
                    .color(if exists { text_primary } else { text_muted }),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );

        button(card_col)
            .on_press(Message::OpenLocalFile(p))
            .padding(7)
            .width(Fill)
            .style(move |_, status| {
                let mut st = ghost_btn_style(status, bg_hover, text_primary, 9.0);
                if st.background.is_none() {
                    st.background = Some(Background::Color(bg_composer));
                }
                st.border = Border {
                    radius: 9.0.into(),
                    width: 1.0,
                    color: border_subtle,
                };
                st
            })
            .into()
    }

    fn view_virtual_hive_boss_row<'a>(&'a self, is_working: bool, head_seq: usize) -> Element<'a, Message> {
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let success = pal.success;
        let danger = pal.danger;
        let honey = Color::from_rgb8(0xF5, 0xB8, 0x2E);

        let bee_badge = canvas(RosterBeeCanvas {
            phase: self.swarm.anim_phase,
            is_boss: true,
            is_working,
            is_failed: false,
            vitality: 1.0,
            profile_col: honey,
            success,
            danger,
            text_muted,
            seed: 0.0,
        })
        .width(Length::Fixed(42.0))
        .height(Length::Fixed(28.0));

        let state_str = if is_working { "начальник · работает" } else { "начальник · спит" };
        let details = column![
            text("@HIVE").size(12.0).font(font_semibold()).color(honey),
            text("Внешний оркестратор роя").size(10.8).color(text_secondary),
            text(format!("{state_str} · #{head_seq}")).size(10.2).color(if is_working { success } else { honey }),
        ]
        .spacing(2)
        .width(Fill);

        container(row![bee_badge, details].spacing(8).align_y(Alignment::Center).width(Fill))
            .padding([8, 10])
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_composer)),
                border: Border {
                    radius: 9.0.into(),
                    width: 1.2,
                    color: Color { a: if is_working { 0.65 } else { 0.35 }, ..honey },
                },
                ..container::Style::default()
            })
            .into()
    }

    fn view_swarm_member_row<'a>(
        &'a self,
        member: &'a SwarmMember,
        vitality: f32,
        seed: f32,
        is_boss: bool,
        is_lead: bool,
    ) -> Element<'a, Message> {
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

        let is_working = member.state == "working";
        let is_failed = member.state == "failed" || member.state == "error";
        let is_withered = !is_boss && !is_working && (vitality < 0.35 || is_failed);
        let pcol = profile_color(&member.profile);
        let base_state = if is_working {
            "работает"
        } else if is_failed {
            "ошибка"
        } else if is_withered {
            "увяла"
        } else {
            "спит"
        };
        let state_label = if is_boss {
            format!("начальник · {base_state}")
        } else if is_lead {
            format!("лид · {base_state}")
        } else {
            base_state.to_string()
        };

        let meta = format!(
            "{state_label} · [{}] · #{} · wakes:{}",
            if member.profile.is_empty() {
                "default"
            } else {
                member.profile.as_str()
            },
            member.last_post_seq,
            member.wake_count
        );

        // Animated mini-bee badge (Boss in cap+cigar, flapping working bee, sleeping Zzz bee, or withered wax)
        let bee_badge = canvas(RosterBeeCanvas {
            phase: self.swarm.anim_phase,
            is_boss,
            is_working,
            is_failed,
            vitality,
            profile_col: pcol,
            success,
            danger,
            text_muted,
            seed,
        })
        .width(Length::Fixed(42.0))
        .height(Length::Fixed(28.0));

        let name_col = if is_withered {
            Color { a: 0.62, ..text_primary }
        } else {
            text_primary
        };
        let mut top_row = row![
            text(format!("@{}", member.name))
                .size(12.0)
                .font(font_semibold())
                .color(name_col),
            space::horizontal(),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .width(Fill);

        if !member.conversation_id.is_empty() {
            let cid = member.conversation_id.clone();
            let prof = member.profile.clone();
            let title = format!("@{}", member.name);
            top_row = top_row.push(
                button(text("Open").size(11.0).font(font_medium()).color(accent))
                    .on_press(Message::OpenSwarmMemberConversation {
                        profile: prof,
                        conversation_id: cid,
                        title,
                    })
                    .padding([2, 8])
                    .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 7.0)),
            );
        }

        let mut details = column![top_row].spacing(2).width(Fill);
        if !member.role.is_empty() {
            let role_col = if is_withered {
                Color { a: 0.55, ..text_muted }
            } else {
                text_secondary
            };
            details = details.push(
                text(member.role.as_str())
                    .size(10.8)
                    .color(role_col)
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .width(Fill),
            );
        }
        let meta_col = if is_withered {
            Color { a: 0.58, ..text_muted }
        } else if is_working {
            success
        } else {
            pcol
        };
        details = details.push(text(meta).size(10.2).color(meta_col));

        let card_row = row![bee_badge, details]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Fill);

        let card_border = if is_working {
            Color { a: 0.45, ..success }
        } else if is_withered {
            Color { a: 0.45, ..border_subtle }
        } else {
            border_subtle
        };
        let card_bg = if is_withered {
            Color { a: 0.55, ..bg_composer }
        } else {
            bg_composer
        };

        container(card_row)
            .padding([7, 9])
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(card_bg)),
                border: Border {
                    radius: 9.0.into(),
                    width: 1.0,
                    color: card_border,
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
        for msg in snap.messages.iter() {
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

        let mut board_col = column![
            container(scrollable(ch_row).direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(3).scroller_width(3),
            )))
            .padding([4, 12])
            .width(Fill),
            scrollable(feed)
                .id(SWARM_BOARD_SCROLL_ID)
                .on_scroll(Message::SwarmBoardScrolled)
                .width(Fill)
                .height(Fill),
        ]
        .width(Fill)
        .height(Fill);

        if self.swarm.board_scroll_paused {
            let honey = Color::from_rgb8(0xF5, 0xB8, 0x2E);
            let honey_bg = Color::from_rgba8(0xF5, 0xB8, 0x2E, 0.16);
            let resume_btn = button(
                row![
                    text("Автопролистывание остановлено — нажмите, чтобы вернуться ↓")
                        .size(11.0)
                        .font(font_semibold())
                        .color(honey),
                ]
                .align_y(Alignment::Center),
            )
            .on_press(Message::SwarmBoardJumpToLatest)
            .padding([6, 12])
            .width(Fill)
            .style(move |_, status| {
                let bg = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    Color::from_rgba8(0xF5, 0xB8, 0x2E, 0.28)
                } else {
                    honey_bg
                };
                button::Style {
                    background: Some(Background::Color(bg)),
                    text_color: honey,
                    border: Border {
                        radius: 0.0.into(),
                        width: 1.0,
                        color: Color { a: 0.45, ..honey },
                    },
                    ..button::Style::default()
                }
            });
            board_col = board_col.push(resume_btn);
        }

        board_col = board_col.push(composer);
        board_col.into()
    }

    fn view_swarm_board_msg<'a>(&'a self, msg: &'a SwarmBoardMessage) -> Element<'a, Message> {
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
        let pcol = profile_color(&msg.profile);

        let profile_tag = if msg.profile.is_empty() {
            String::new()
        } else {
            format!("[{}]", msg.profile)
        };
        let header = row![
            text(format!("#{}", msg.seq))
                .size(10.5)
                .font(font_medium())
                .color(accent),
            text(format!("@{}", msg.author))
                .size(11.5)
                .font(font_semibold())
                .color(text_primary),
            text(profile_tag).size(10.5).color(pcol),
            text(format!("#{}", msg.channel))
                .size(10.5)
                .color(text_muted),
            space::horizontal(),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let body_el: Element<'a, Message> =
            if let Some(parsed) = self.swarm.parsed_board_markdown(msg.seq) {
                markdown_view::view(
                    parsed,
                    self.palette.markdown_settings_compact(),
                    &self.palette,
                    self.locale,
                    RenderContext {
                        message_idx: msg.seq,
                        copy_target: CopyTarget::SwarmBoard(msg.seq),
                        generated_images: &[],
                        artifacts: &[],
                        artifact_metas: &[],
                        image_cache: &self.library_image_cache,
                        failed_images: &self.failed_image_keys,
                        inflight_images: &self.inflight_image_keys,
                        loading_phase: self.loading_phase,
                    },
                )
            } else {
                text(msg.text.as_str())
                    .size(11.5)
                    .color(text_secondary)
                    .into()
            };
        let mut card = column![header, body_el].spacing(5);

        if !msg.mentions.is_empty() {
            let mentions = msg
                .mentions
                .iter()
                .map(|m| format!("@{m}"))
                .collect::<Vec<_>>()
                .join(" ");
            card = card.push(text(mentions).size(10.5).color(accent));
        }

        for shot in msg.screenshots.iter().take(3) {
            card = card.push(self.view_swarm_screenshot_card(shot));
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

    /// Confirmation modal for deleting a Swarm session with an optional checkbox to also delete its chats.
    pub(crate) fn view_swarm_delete_modal(&self) -> Element<'_, Message> {
        let Some(swarm_id) = self.swarm.delete_confirm_swarm_id.as_deref() else {
            return space::horizontal().into();
        };
        let pal = &self.palette;
        let bg_popover = pal.bg_popover;
        let bg_chip = pal.bg_chip;
        let bg_hover = pal.bg_hover;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let danger = pal.danger;
        let danger_soft = Color::from_rgba(danger.r, danger.g, danger.b, 0.14);
        let deleting = self.swarm.deleting_swarm;
        let include_chats = self.swarm.delete_confirm_include_chats;
        let chat_count = self.swarm.delete_confirm_chat_count;

        let backdrop_content = container(space::horizontal())
            .width(Fill)
            .height(Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.50))),
                ..container::Style::default()
            });
        let backdrop: Element<'_, Message> = if deleting {
            backdrop_content.into()
        } else {
            mouse_area(backdrop_content)
                .on_press(Message::CancelDeleteSwarm)
                .into()
        };

        let header_row = row![
            container(Icon::Trash.view(16.0, danger))
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(32.0))
                .center(Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(danger_soft)),
                    border: Border {
                        radius: 10.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }),
            text("Удалить сессию улья?")
                .size(17)
                .font(font_semibold())
                .color(text_strong),
            space::horizontal(),
            button(container(Icon::Close.view(15.0, text_secondary)).center(Fill))
                .on_press_maybe((!deleting).then_some(Message::CancelDeleteSwarm))
                .padding(0)
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(28.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_primary, 14.0)),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let description = text(format!(
            "Сессия «{swarm_id}», её доска сообщений и состав агентов будут безвозвратно удалены с диска."
        ))
        .size(13.0)
        .color(text_secondary);

        let checkbox_box = container(if include_chats {
            Element::from(Icon::Check.view(12.0, Color::WHITE))
        } else {
            space::horizontal().into()
        })
        .width(Length::Fixed(18.0))
        .height(Length::Fixed(18.0))
        .center(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(if include_chats {
                danger
            } else {
                Color::TRANSPARENT
            })),
            border: Border {
                radius: 5.0.into(),
                width: 1.5,
                color: if include_chats { danger } else { text_muted },
            },
            ..container::Style::default()
        });

        let checkbox_label = if chat_count > 0 {
            format!("Также удалить чаты, принадлежащие этой сессии улья ({chat_count})")
        } else {
            "Также удалить чаты, принадлежащие этой сессии улья".to_string()
        };

        let mut checkbox_text_col = column![
            text(checkbox_label)
                .size(13.0)
                .font(font_medium())
                .color(text_primary),
        ]
        .spacing(3);
        if include_chats {
            checkbox_text_col = checkbox_text_col.push(
                text("Все чаты агентов этой сессии будут удалены во всех локальных профилях.")
                    .size(11.5)
                    .color(danger),
            );
        }

        let checkbox_row = button(
            row![checkbox_box, checkbox_text_col]
                .spacing(10)
                .align_y(Alignment::Center)
                .width(Fill),
        )
        .on_press_maybe((!deleting).then_some(Message::ToggleDeleteSwarmChats))
        .padding([10, 12])
        .width(Fill)
        .style(move |_, status| {
            let bg = match status {
                button::Status::Hovered | button::Status::Pressed => bg_hover,
                _ => bg_chip,
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: text_primary,
                border: Border {
                    radius: 12.0.into(),
                    width: 1.0,
                    color: if include_chats {
                        Color::from_rgba(danger.r, danger.g, danger.b, 0.55)
                    } else {
                        border_subtle
                    },
                },
                ..button::Style::default()
            }
        });

        let mut body_col = column![description, checkbox_row].spacing(12).width(Fill);
        if let Some(err) = self.swarm.error.as_deref() {
            body_col = body_col.push(
                container(text(err).size(12.0).color(danger))
                    .padding([8, 10])
                    .width(Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(danger_soft)),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: Color::from_rgba(danger.r, danger.g, danger.b, 0.35),
                        },
                        ..container::Style::default()
                    }),
            );
        }

        let footer_row = row![
            space::horizontal(),
            button(
                text("Отмена")
                    .size(13.0)
                    .font(font_medium())
                    .color(text_primary),
            )
            .on_press_maybe((!deleting).then_some(Message::CancelDeleteSwarm))
            .padding([8, 16])
            .style(move |_, status| {
                let bg = match status {
                    button::Status::Hovered | button::Status::Pressed => bg_hover,
                    _ => bg_chip,
                };
                button::Style {
                    background: Some(Background::Color(bg)),
                    text_color: text_primary,
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: border_subtle,
                    },
                    ..button::Style::default()
                }
            }),
            button(
                text(if deleting { "Удаление..." } else { "Удалить" })
                    .size(13.0)
                    .font(font_semibold())
                    .color(Color::WHITE),
            )
            .on_press_maybe((!deleting).then_some(Message::ConfirmDeleteSwarm))
            .padding([8, 18])
            .style(move |_, status| {
                let bg = match status {
                    button::Status::Disabled => {
                        Color::from_rgba(danger.r, danger.g, danger.b, 0.45)
                    }
                    button::Status::Hovered => Color::from_rgba(danger.r, danger.g, danger.b, 0.88),
                    button::Status::Pressed => Color::from_rgba(danger.r, danger.g, danger.b, 0.76),
                    _ => danger,
                };
                button::Style {
                    background: Some(Background::Color(bg)),
                    text_color: Color::WHITE,
                    border: Border {
                        radius: 10.0.into(),
                        ..Border::default()
                    },
                    ..button::Style::default()
                }
            }),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let card = container(column![header_row, body_col, footer_row].spacing(16))
            .width(Length::Fixed(460.0))
            .padding(20)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_popover)),
                border: Border {
                    radius: 18.0.into(),
                    width: 1.0,
                    color: border_subtle,
                },
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.30),
                    offset: Vector::new(0.0, 12.0),
                    blur_radius: 34.0,
                },
                ..container::Style::default()
            });

        stack![backdrop, container(card).center(Fill)]
            .width(Fill)
            .height(Fill)
            .into()
    }
}

struct OwnedSwarmHiveCanvas {
    snap: SwarmSnapshot,
    phase: f32,
    replay_cursor: Option<f32>,
    bg: Color,
    bg_card: Color,
    border: Color,
    text_primary: Color,
    text_muted: Color,
    accent: Color,
    success: Color,
    danger: Color,
    compact: bool,
}

impl<Message> canvas::Program<Message> for OwnedSwarmHiveCanvas {
    type State = ();

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let prog = SwarmHiveCanvas {
            snap: Some(&self.snap),
            phase: self.phase,
            flight_starts: None,
            wake_bursts: None,
            replay_cursor: self.replay_cursor,
            bg: self.bg,
            bg_card: self.bg_card,
            border: self.border,
            text_primary: self.text_primary,
            text_muted: self.text_muted,
            accent: self.accent,
            success: self.success,
            danger: self.danger,
            compact: self.compact,
            show_all_members: true,
        };
        <SwarmHiveCanvas<'_> as canvas::Program<Message>>::draw(
            &prog, state, renderer, theme, bounds, cursor,
        )
    }
}

struct OwnedSwarmTimelineCanvas {
    snap: SwarmSnapshot,
    phase: f32,
    replay_cursor: Option<f32>,
    bg_card: Color,
    border: Color,
    text_primary: Color,
    text_muted: Color,
    accent: Color,
    success: Color,
    danger: Color,
}

impl<Message> canvas::Program<Message> for OwnedSwarmTimelineCanvas {
    type State = ();

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let prog = SwarmTimelineCanvas {
            snap: &self.snap,
            phase: self.phase,
            replay_cursor: self.replay_cursor,
            bg_card: self.bg_card,
            border: self.border,
            text_primary: self.text_primary,
            text_muted: self.text_muted,
            accent: self.accent,
            success: self.success,
            danger: self.danger,
        };
        <SwarmTimelineCanvas<'_> as canvas::Program<Message>>::draw(
            &prog, state, renderer, theme, bounds, cursor,
        )
    }
}
