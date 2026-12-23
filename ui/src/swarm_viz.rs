use std::collections::{BTreeMap, HashMap};
use std::f32::consts::{PI, TAU};

use iced::alignment::{Horizontal, Vertical};
use iced::mouse;
use iced::widget::canvas::{self, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

use crate::ipc_swarm::{
    SwarmBoardMessage, SwarmMember, SwarmPlan, SwarmPlanGoal, SwarmPlanThread, SwarmProfileSlot,
    SwarmSnapshot,
};
use crate::theme::{font_medium, font_semibold};

pub const FLIGHT_DURATION_SECS: f32 = 1.65;

/// Deterministic accent color per account profile so cross-account bees & nodes are easy to tell apart.
pub fn profile_color(profile: &str) -> Color {
    match profile.trim() {
        "" | "default" | "1" => Color::from_rgb8(0xF5, 0xB8, 0x2E), // Honey gold (acc 1)
        "2" => Color::from_rgb8(0x38, 0xBD, 0xF8),                  // Sky cyan (acc 2)
        "3" => Color::from_rgb8(0x34, 0xD3, 0x99),                  // Emerald mint (acc 3)
        "4" => Color::from_rgb8(0xA7, 0x8B, 0xFA),                  // Violet (acc 4)
        "5" => Color::from_rgb8(0xFB, 0x71, 0x85),                  // Rose (acc 5)
        other => {
            let hash = other
                .bytes()
                .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
            let palette = [
                Color::from_rgb8(0xF5, 0xB8, 0x2E),
                Color::from_rgb8(0x38, 0xBD, 0xF8),
                Color::from_rgb8(0x34, 0xD3, 0x99),
                Color::from_rgb8(0xA7, 0x8B, 0xFA),
                Color::from_rgb8(0xFB, 0x92, 0x3C),
            ];
            palette[(hash as usize) % palette.len()]
        }
    }
}

pub fn state_color(state: &str, accent: Color, success: Color, danger: Color, muted: Color) -> Color {
    match state {
        "working" => success,
        "waiting" => accent,
        "failed" | "error" => danger,
        _ => muted,
    }
}

#[derive(Debug, Clone)]
pub struct SwarmEdge {
    pub from_idx: Option<usize>, // None => Central Hive Hub
    pub to_idx: Option<usize>,   // None => Central Hive Hub
    pub seq: usize,
    pub profile: String,
}

/// Extract directed communication arcs from board messages.
pub fn extract_edges(snap: &SwarmSnapshot) -> Vec<SwarmEdge> {
    let mut name_to_idx: HashMap<String, usize> = HashMap::new();
    for (i, m) in snap.members.iter().enumerate() {
        name_to_idx.insert(m.name.to_lowercase(), i);
    }

    let mut edges = Vec::new();
    for msg in &snap.messages {
        let from_idx = name_to_idx.get(&msg.author.to_lowercase()).copied();
        if msg.mentions.is_empty() {
            edges.push(SwarmEdge {
                from_idx,
                to_idx: None,
                seq: msg.seq,
                profile: msg.profile.clone(),
            });
        } else {
            for target in &msg.mentions {
                let to_idx = name_to_idx.get(&target.to_lowercase()).copied();
                if from_idx != to_idx {
                    edges.push(SwarmEdge {
                        from_idx,
                        to_idx,
                        seq: msg.seq,
                        profile: msg.profile.clone(),
                    });
                }
            }
        }
    }
    edges
}

/// Build a rich multi-account demo snapshot so users can preview the animated Bee Hive & Replay anytime.
pub fn build_demo_snapshot(phase: f32) -> SwarmSnapshot {
    let tick = (phase * 0.45) as usize;
    let working_cycle = tick % 5;

    let mut profile_slots = BTreeMap::new();
    for (p, active) in [("default", 2usize), ("2", 1), ("3", 2), ("4", 1)] {
        profile_slots.insert(
            p.to_string(),
            SwarmProfileSlot {
                profile: p.to_string(),
                active,
                limit: 15,
                online: true,
            },
        );
    }

    let state_for = |idx: usize| -> String {
        if idx == 0 || idx == working_cycle {
            "working".to_string()
        } else {
            "waiting".to_string()
        }
    };

    let members = vec![
        SwarmMember {
            name: "queen-1".to_string(),
            role: "Orchestrator".to_string(),
            profile: "default".to_string(),
            state: state_for(0),
            channels: vec!["main".into(), "plan".into()],
            last_post_seq: 9,
            wake_count: 4,
            ..Default::default()
        },
        SwarmMember {
            name: "coder-3".to_string(),
            role: "Rust UI".to_string(),
            profile: "3".to_string(),
            state: state_for(1),
            channels: vec!["main".into(), "ui".into()],
            last_post_seq: 8,
            wake_count: 3,
            ..Default::default()
        },
        SwarmMember {
            name: "backend-3".to_string(),
            role: "Go Daemon".to_string(),
            profile: "3".to_string(),
            state: state_for(2),
            channels: vec!["main".into(), "ipc".into()],
            last_post_seq: 7,
            wake_count: 2,
            ..Default::default()
        },
        SwarmMember {
            name: "qa-4".to_string(),
            role: "Verifier".to_string(),
            profile: "4".to_string(),
            state: state_for(3),
            channels: vec!["main".into(), "qa".into()],
            last_post_seq: 6,
            wake_count: 3,
            ..Default::default()
        },
        SwarmMember {
            name: "reviewer-2".to_string(),
            role: "Audit".to_string(),
            profile: "2".to_string(),
            state: state_for(4),
            channels: vec!["main".into(), "qa".into()],
            last_post_seq: 5,
            wake_count: 2,
            ..Default::default()
        },
    ];

    let messages = vec![
        SwarmBoardMessage {
            seq: 1,
            author: "queen-1".into(),
            profile: "default".into(),
            channel: "main".into(),
            text: "Dispatching Hive UI canvas + IPC sync across accounts 1, 2, 3, 4.".into(),
            mentions: vec!["coder-3".into(), "backend-3".into()],
            ..Default::default()
        },
        SwarmBoardMessage {
            seq: 2,
            author: "backend-3".into(),
            profile: "3".into(),
            channel: "ipc".into(),
            text: "Unix socket /v1/swarms streaming live int64 timestamps & slot pools.".into(),
            mentions: vec!["coder-3".into()],
            ..Default::default()
        },
        SwarmBoardMessage {
            seq: 3,
            author: "coder-3".into(),
            profile: "3".into(),
            channel: "ui".into(),
            text: "Event-driven one-shot bees + sleep Zzz & wake bursts ready.".into(),
            mentions: vec!["qa-4".into()],
            ..Default::default()
        },
        SwarmBoardMessage {
            seq: 4,
            author: "qa-4".into(),
            profile: "4".into(),
            channel: "qa".into(),
            text: "Running Rust tests + clippy -D warnings on swarm_viz & swarm_export.".into(),
            mentions: vec!["reviewer-2".into()],
            ..Default::default()
        },
        SwarmBoardMessage {
            seq: 5,
            author: "reviewer-2".into(),
            profile: "2".into(),
            channel: "qa".into(),
            text: "Replay scrubber and MP4 video exporter verified.".into(),
            mentions: vec!["queen-1".into()],
            ..Default::default()
        },
        SwarmBoardMessage {
            seq: 6,
            author: "qa-4".into(),
            profile: "4".into(),
            channel: "main".into(),
            text: "Timeline swimlanes + inline screenshot thumbnails checked OK.".into(),
            mentions: vec!["queen-1".into(), "coder-3".into()],
            ..Default::default()
        },
        SwarmBoardMessage {
            seq: 7,
            author: "backend-3".into(),
            profile: "3".into(),
            channel: "main".into(),
            text: "All 4 account pools healthy (6/60 slots active).".into(),
            mentions: vec!["queen-1".into()],
            ..Default::default()
        },
        SwarmBoardMessage {
            seq: 8,
            author: "coder-3".into(),
            profile: "3".into(),
            channel: "ui".into(),
            text: "One-shot message flights & Queen Bee crown animation tuned at 30 FPS.".into(),
            mentions: vec!["queen-1".into()],
            ..Default::default()
        },
        SwarmBoardMessage {
            seq: 9,
            author: "queen-1".into(),
            profile: "default".into(),
            channel: "main".into(),
            text: "Hive synchronized — ready for live multi-account tasks!".into(),
            mentions: vec!["coder-3".into(), "qa-4".into()],
            ..Default::default()
        },
    ];

    let mut tasks = BTreeMap::new();
    tasks.insert("queen-1".into(), "Coordinate 4-account swarm".into());
    tasks.insert("coder-3".into(), "Render Rust Hive & Bees".into());
    tasks.insert("backend-3".into(), "Aggregate profile slots".into());
    tasks.insert("qa-4".into(), "Verify clippy & tests".into());
    tasks.insert("reviewer-2".into(), "Check idle CPU guard".into());

    SwarmSnapshot {
        swarm_id: "demo-hive-134".into(),
        plan: SwarmPlan {
            goal: Some(SwarmPlanGoal {
                title: "Multi-Account Bee Hive Demo".into(),
                line: "Event-driven bees, sleep/wake & replay across profiles 1, 2, 3, 4".into(),
            }),
            tasks,
            threads: vec![
                SwarmPlanThread {
                    id: "t1".into(),
                    title: "Hive Canvas & Bees".into(),
                    goal: "One-shot flights + sleeping Zzz + wake bursts".into(),
                    now: "Bees fly once per message & wake target nodes".into(),
                    state: "active".into(),
                    tasks: vec![
                        "Event-driven carrier flights".into(),
                        "Sleep Zzz & wake ripple".into(),
                    ],
                },
                SwarmPlanThread {
                    id: "t2".into(),
                    title: "Replay & MP4 Export".into(),
                    goal: "Scrub message history & export H.264 video".into(),
                    now: "Ready to replay or export MP4".into(),
                    state: "active".into(),
                    tasks: vec!["Replay scrubber".into(), "ffmpeg MP4 export".into()],
                },
            ],
            stopped: false,
            stop_reason: String::new(),
            updated_at: 0,
        },
        head_seq: 9,
        members,
        messages,
        screenshots: Vec::new(),
        channels: vec!["main".into(), "ui".into(), "ipc".into(), "qa".into()],
        profile_slots,
        total_active: 6,
        total_capacity: 60,
    }
}

/// Interactive animated Bee Hive topology canvas (`iced::widget::Canvas`).
///
/// Carrier bees fly **once** per message (either when a new message arrives live or as
/// `replay_cursor` passes `edge.seq` during Replay). Agent bees visibly sleep (`Zzz`) when
/// waiting/idle, burst awake on arrival/mention, and forage while `working`.
pub struct SwarmHiveCanvas<'a> {
    pub snap: Option<&'a SwarmSnapshot>,
    pub phase: f32,
    pub flight_starts: Option<&'a HashMap<usize, f32>>,
    pub wake_bursts: Option<&'a HashMap<String, f32>>,
    pub replay_cursor: Option<f32>,
    pub bg: Color,
    pub bg_card: Color,
    pub border: Color,
    pub text_primary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub success: Color,
    pub danger: Color,
    pub compact: bool,
    pub show_all_members: bool,
}

impl<Message> canvas::Program<Message> for SwarmHiveCanvas<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let w = bounds.width.max(1.0);
        let h = bounds.height.max(1.0);
        let center = Point::new(w * 0.5, h * 0.5);

        // 1. Subtle dark/light backdrop + golden honeycomb hex background grid
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), self.bg_card);
        draw_honeycomb_grid(&mut frame, w, h, self.phase, self.border);

        let honey_gold = Color::from_rgb8(0xF5, 0xB8, 0x2E);
        let honey_glow = Color::from_rgba8(0xF5, 0xB8, 0x2E, 0.16);

        // 2. Select visible agents (Focus top 14 active/recent by default when > 14 agents;
        //    or 2-ring concentric layout in All mode so 50-100+ agents stay readable).
        let all_members: &[SwarmMember] = self.snap.map(|s| s.members.as_slice()).unwrap_or(&[]);
        let total_n = all_members.len();
        let ref_seq = self
            .replay_cursor
            .map(|c| c.ceil() as usize)
            .unwrap_or_else(|| self.snap.map(|s| s.head_seq).unwrap_or(1))
            .max(1);

        let edges = self.snap.map(extract_edges).unwrap_or_default();
        let mut member_recent_seq = vec![0usize; total_n];
        for (i, m) in all_members.iter().enumerate() {
            member_recent_seq[i] = m.last_post_seq;
        }
        for edge in &edges {
            if edge.seq <= ref_seq {
                if let Some(fi) = edge.from_idx {
                    member_recent_seq[fi] = member_recent_seq[fi].max(edge.seq);
                }
                if let Some(ti) = edge.to_idx {
                    member_recent_seq[ti] = member_recent_seq[ti].max(edge.seq);
                }
            }
        }

        let mut ranked: Vec<usize> = (0..total_n).collect();
        ranked.sort_by(|&a, &b| {
            let ma = &all_members[a];
            let mb = &all_members[b];
            let wa = usize::from(ma.state == "working");
            let wb = usize::from(mb.state == "working");
            wb.cmp(&wa)
                .then_with(|| member_recent_seq[b].cmp(&member_recent_seq[a]))
                .then_with(|| mb.wake_count.cmp(&ma.wake_count))
                .then_with(|| ma.name.cmp(&mb.name))
        });

        let focus_cap = if self.compact { 10 } else { 14 };
        let focused = !self.show_all_members && total_n > focus_cap;
        let visible_indices: Vec<usize> = if focused {
            ranked.into_iter().take(focus_cap).collect()
        } else {
            ranked
        };
        let n = visible_indices.len();
        let mut orig_to_vis: HashMap<usize, usize> = HashMap::with_capacity(n);
        for (vis_i, &orig_i) in visible_indices.iter().enumerate() {
            orig_to_vis.insert(orig_i, vis_i);
        }

        let two_ring = n > 14;
        let inner_count = if two_ring { 12.min(n) } else { n };
        let outer_count = n.saturating_sub(inner_count);
        let dense = n > 10;
        let hub_r = if self.compact {
            19.0
        } else if two_ring {
            21.0
        } else if dense {
            22.0
        } else {
            26.0
        };
        let node_r = if self.compact {
            15.0
        } else if two_ring {
            14.5
        } else if dense {
            16.0
        } else {
            21.0
        };
        let orbit_rx = (w * if two_ring { 0.28 } else if dense { 0.36 } else { 0.34 })
            .max(hub_r + node_r + 16.0);
        let orbit_ry = (h * if two_ring { 0.27 } else if dense { 0.36 } else { 0.34 })
            .max(hub_r + node_r + 12.0);
        let outer_rx = (w * 0.44).max(orbit_rx + 26.0);
        let outer_ry = (h * 0.43).max(orbit_ry + 24.0);

        let mut node_pts = Vec::with_capacity(n);
        let mut is_outer_ring = Vec::with_capacity(n);
        for i in 0..n {
            if i < inner_count {
                let angle = -PI * 0.5 + TAU * (i as f32) / (inner_count.max(1) as f32);
                let x = center.x + orbit_rx * angle.cos();
                let y = center.y + orbit_ry * angle.sin();
                node_pts.push(Point::new(x, y));
                is_outer_ring.push(false);
            } else {
                let oi = i - inner_count;
                let angle = -PI * 0.5 + TAU * (oi as f32) / (outer_count.max(1) as f32);
                let x = center.x + outer_rx * angle.cos();
                let y = center.y + outer_ry * angle.sin();
                node_pts.push(Point::new(x, y));
                is_outer_ring.push(true);
            }
        }

        // Subtle orbital guide ring(s)
        if n > 0 {
            let orbit_ring = ellipse_path(center.x, center.y, orbit_rx, orbit_ry);
            frame.stroke(
                &orbit_ring,
                Stroke {
                    style: canvas::Style::Solid(Color { a: 0.22, ..self.border }),
                    width: 1.0,
                    ..Stroke::default()
                },
            );
            if outer_count > 0 {
                let outer_ring = ellipse_path(center.x, center.y, outer_rx, outer_ry);
                frame.stroke(
                    &outer_ring,
                    Stroke {
                        style: canvas::Style::Solid(Color { a: 0.14, ..self.border }),
                        width: 1.0,
                        ..Stroke::default()
                    },
                );
            }
        }

        // 3. Evaluate edges mapped to visible nodes, aggregate top-24 historical links,
        //    and determine one-shot flight progress (NO infinite loop!).
        type ActiveFlight = (usize, Option<usize>, Option<usize>, Color, f32);
        let mut active_flights: Vec<ActiveFlight> = Vec::new();
        let mut replay_awake = vec![false; n];
        let mut node_wake_progress = vec![0.0_f32; n];
        type EdgeKey = (Option<usize>, Option<usize>);
        type EdgeStats = (usize, usize, Color, usize);
        let mut past_edges: HashMap<EdgeKey, EdgeStats> = HashMap::new();

        for (idx, edge) in edges.iter().enumerate() {
            let vis_from = match edge.from_idx {
                Some(fi) => match orig_to_vis.get(&fi).copied() {
                    Some(v) => Some(v),
                    None => continue,
                },
                None => None,
            };
            let vis_to = match edge.to_idx {
                Some(ti) => match orig_to_vis.get(&ti).copied() {
                    Some(v) => Some(v),
                    None => continue,
                },
                None => None,
            };
            let p0 = vis_from.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            let p2 = vis_to.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            if (p0.x - p2.x).hypot(p0.y - p2.y) < 4.0 {
                continue;
            }

            let flight_t: Option<f32> = if let Some(rc) = self.replay_cursor {
                let raw = rc - (edge.seq as f32 - 1.0);
                if raw < 0.0 {
                    continue;
                }
                if let Some(fi) = vis_from && raw <= 1.35 {
                    replay_awake[fi] = true;
                }
                if let Some(ti) = vis_to && (0.85..=2.2).contains(&raw) {
                    replay_awake[ti] = true;
                    if raw <= 1.5 {
                        node_wake_progress[ti] = ((raw - 0.85) / 0.65).clamp(0.0, 1.0);
                    }
                }
                Some(raw)
            } else {
                self.flight_starts
                    .and_then(|m| m.get(&edge.seq))
                    .map(|start| (self.phase - *start) / FLIGHT_DURATION_SECS)
            };

            let is_flying = flight_t.is_some_and(|t| (0.0..=1.0).contains(&t));
            let is_arriving = flight_t.is_some_and(|t| t > 1.0 && t <= 1.45);
            if is_arriving && let Some(ti) = vis_to {
                let wp = ((flight_t.unwrap_or(1.0) - 1.0) / 0.45).clamp(0.0, 1.0);
                node_wake_progress[ti] = node_wake_progress[ti].max(wp);
            }

            let edge_col = profile_color(&edge.profile);
            let entry = past_edges
                .entry((vis_from, vis_to))
                .or_insert((0, edge.seq, edge_col, idx));
            entry.0 += 1;
            if edge.seq >= entry.1 {
                entry.1 = edge.seq;
                entry.2 = edge_col;
            }

            if is_flying && let Some(t) = flight_t {
                active_flights.push((idx, vis_from, vis_to, edge_col, t));
            }
        }

        // Draw top-24 aggregated past connections (by recency & traffic) so dense swarms stay legible
        let mut sorted_past: Vec<_> = past_edges.into_iter().collect();
        sorted_past.sort_by(|a, b| b.1.1.cmp(&a.1.1).then_with(|| b.1.0.cmp(&a.1.0)));
        for ((from_idx, to_idx), (count, last_seq, edge_col, curve_idx)) in sorted_past.into_iter().take(24) {
            let p0 = from_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            let p2 = to_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            let ctrl = bezier_control_point(p0, p2, curve_idx);
            let arc = Path::new(|b| {
                b.move_to(p0);
                b.quadratic_curve_to(ctrl, p2);
            });
            let age = ref_seq.saturating_sub(last_seq) as f32;
            let recency = (1.0 - (age / 40.0).min(0.65)).clamp(0.35, 1.0);
            let freq_boost = ((count as f32).ln_1p() * 0.11).min(0.22);
            let alpha = (0.18 * recency + freq_boost).clamp(0.15, 0.44);
            let width = ((if self.compact { 1.0 } else { 1.2 }) + (count as f32).ln_1p() * 0.35)
                .min(if self.compact { 2.0 } else { 2.5 });
            frame.stroke(
                &arc,
                Stroke {
                    style: canvas::Style::Solid(Color { a: alpha, ..edge_col }),
                    width,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                },
            );
        }

        // Highlight currently in-flight arcs on top of historical links
        for (idx, vis_from, vis_to, edge_col, _t) in &active_flights {
            let p0 = vis_from.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            let p2 = vis_to.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            let ctrl = bezier_control_point(p0, p2, *idx);
            let arc = Path::new(|b| {
                b.move_to(p0);
                b.quadratic_curve_to(ctrl, p2);
            });
            frame.stroke(
                &arc,
                Stroke {
                    style: canvas::Style::Solid(Color { a: 0.78, ..*edge_col }),
                    width: if self.compact { 2.0 } else { 2.6 },
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                },
            );
        }

        // Also incorporate explicit live wake_bursts
        if self.replay_cursor.is_none()
            && let Some(bursts) = self.wake_bursts
        {
            for (vis_i, &orig_i) in visible_indices.iter().enumerate() {
                let m = &all_members[orig_i];
                if let Some(start) = bursts.get(&m.name.to_lowercase()) {
                    let dt = self.phase - *start;
                    if (0.0..=1.2).contains(&dt) {
                        node_wake_progress[vis_i] = node_wake_progress[vis_i].max(dt / 1.2);
                    }
                }
            }
        }

        // 4. Central Hive Hub hexagon with warm pulsing honey halo
        let pulse = 0.5 + 0.5 * (self.phase * 2.4).sin();
        let halo_hex = hex_path(center, hub_r + 5.0 + pulse * 4.5);
        frame.fill(&halo_hex, Color { a: 0.10 + 0.10 * pulse, ..honey_gold });

        let hub_hex = hex_path(center, hub_r);
        frame.fill(&hub_hex, self.bg);
        frame.fill(&hub_hex, honey_glow);
        frame.stroke(
            &hub_hex,
            Stroke {
                style: canvas::Style::Solid(honey_gold),
                width: 2.0,
                line_join: LineJoin::Round,
                ..Stroke::default()
            },
        );

        let hub_label = if self.replay_cursor.is_some() {
            "REPLAY"
        } else if let Some(s) = self.snap {
            if s.plan.stopped { "STOP" } else { "HIVE" }
        } else {
            "HIVE"
        };
        frame.fill_text(canvas::Text {
            content: hub_label.to_string(),
            position: Point::new(center.x, center.y + if self.compact { 5.0 } else { 7.0 }),
            color: honey_gold,
            size: iced::Pixels(if self.compact { 8.0 } else { 9.0 }),
            font: font_semibold(),
            align_x: Horizontal::Center.into(),
            align_y: Vertical::Center,
            ..canvas::Text::default()
        });

        // 5. Agent Hexagon Nodes + Wake Ripples + Awake/Sleeping Bees
        for (i, &orig_i) in visible_indices.iter().enumerate() {
            let m = &all_members[orig_i];
            let pt = node_pts[i];
            let outer = is_outer_ring[i];
            let pcol = profile_color(&m.profile);
            let scol = state_color(&m.state, self.accent, self.success, self.danger, self.text_muted);
            let is_awake = if self.replay_cursor.is_some() {
                replay_awake[i]
            } else {
                m.state == "working"
            };
            let is_failed = m.state == "failed" || m.state == "error";

            if outer {
                // Compact mini-hex for quiet/idle outer-ring agents (zero label/Zzz clutter)
                let mini_r = 6.5;
                let hex = hex_path(pt, mini_r);
                frame.fill(&hex, self.bg);
                frame.fill(&hex, Color { a: if is_awake { 0.35 } else { 0.14 }, ..pcol });
                frame.stroke(
                    &hex,
                    Stroke {
                        style: canvas::Style::Solid(if is_failed { self.danger } else { pcol }),
                        width: if is_awake { 1.6 } else { 1.0 },
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    },
                );
                let dot_c = if is_awake { self.success } else { scol };
                frame.fill(&Path::circle(pt, 2.2), dot_c);
                continue;
            }

            // Expanding golden wake ripple when bee wakes up or receives a message
            let wp = node_wake_progress[i];
            if wp > 0.01 {
                let ring_r = node_r + 4.0 + wp * 18.0;
                frame.stroke(
                    &Path::circle(pt, ring_r),
                    Stroke {
                        style: canvas::Style::Solid(Color { a: (1.0 - wp) * 0.85, ..honey_gold }),
                        width: 2.2 * (1.0 - wp * 0.5),
                        ..Stroke::default()
                    },
                );
            }

            if is_awake {
                let node_pulse = 0.5 + 0.5 * (self.phase * 3.6 + i as f32 * 1.1).sin();
                let aura = hex_path(pt, node_r + 4.0 + node_pulse * 4.0);
                frame.fill(&aura, Color { a: 0.14 + 0.12 * node_pulse, ..self.success });
            }

            let hex = hex_path(pt, node_r);
            frame.fill(&hex, self.bg);
            frame.fill(&hex, Color { a: if is_awake { 0.16 } else { 0.07 }, ..pcol });
            frame.stroke(
                &hex,
                Stroke {
                    style: canvas::Style::Solid(if is_failed { self.danger } else { pcol }),
                    width: if is_awake { 2.1 } else { 1.3 },
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                },
            );

            // Status indicator dot on top-right vertex of hex
            let dot_pt = Point::new(pt.x + node_r * 0.68, pt.y - node_r * 0.58);
            let dot_c = if is_awake { self.success } else { scol };
            frame.fill(&Path::circle(dot_pt, 3.8), dot_c);
            frame.stroke(
                &Path::circle(dot_pt, 3.8),
                Stroke {
                    style: canvas::Style::Solid(self.bg),
                    width: 1.2,
                    ..Stroke::default()
                },
            );

            // Profile badge inside hex
            let prof_short = if m.profile.is_empty() || m.profile == "default" {
                "1".to_string()
            } else {
                m.profile.clone()
            };
            frame.fill_text(canvas::Text {
                content: format!("#{prof_short}"),
                position: pt,
                color: pcol,
                size: iced::Pixels(if self.compact { 9.5 } else { 10.5 }),
                font: font_semibold(),
                align_x: Horizontal::Center.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });

            // Agent @name label: push radially outward for dense rings to prevent overlap
            let short_name = truncate_label(
                &m.name,
                if self.compact || dense { 9 } else { 13 },
            );
            let label_pos = if dense {
                let vx = pt.x - center.x;
                let vy = pt.y - center.y;
                let dist = vx.hypot(vy).max(1.0);
                let out = node_r + 11.0;
                Point::new(pt.x + (vx / dist) * out, pt.y + (vy / dist) * out)
            } else {
                Point::new(pt.x, pt.y + node_r + 9.0)
            };
            frame.fill_text(canvas::Text {
                content: format!("@{short_name}"),
                position: label_pos,
                color: self.text_primary,
                size: iced::Pixels(if self.compact || dense { 8.5 } else { 10.0 }),
                font: font_medium(),
                align_x: Horizontal::Center.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });

            // Agent's own bee: awake & foraging if working, perched sleeping with fixed-size Zzz if waiting
            let bee_scale = if self.compact || dense { 0.72 } else { 0.88 };
            if is_awake {
                let a = self.phase * 1.9 + i as f32 * 2.1;
                let bx = pt.x + (node_r + 9.0) * a.cos();
                let by = pt.y + (node_r + 6.5) * (a * 2.0).sin() * 0.65;
                let dx = -(node_r + 9.0) * a.sin();
                let dy = (node_r + 6.5) * 2.0 * (a * 2.0).cos() * 0.65;
                draw_bee(
                    &mut frame,
                    Point::new(bx, by),
                    dy.atan2(dx),
                    self.phase * 1.2 + i as f32,
                    bee_scale,
                    false,
                    false,
                );
            } else {
                let sleep_pt = Point::new(pt.x - node_r * 0.72, pt.y - node_r * 0.68);
                draw_bee(
                    &mut frame,
                    sleep_pt,
                    -0.2,
                    self.phase + i as f32 * 1.3,
                    bee_scale * 0.90,
                    false,
                    true,
                );
                // Fixed constant font size (8.5px) so glyphon's GPU glyph atlas never overflows!
                if !self.compact && !two_ring {
                    let drift = (self.phase * 0.65 + i as f32 * 0.41) % 1.0;
                    let z_col = Color {
                        a: (1.0 - drift).clamp(0.15, 0.80),
                        ..self.text_muted
                    };
                    frame.fill_text(canvas::Text {
                        content: if drift < 0.5 { "z".into() } else { "Zzz".into() },
                        position: Point::new(sleep_pt.x + 8.0 + drift * 5.0, sleep_pt.y - 7.0 - drift * 9.0),
                        color: z_col,
                        size: iced::Pixels(8.5),
                        font: font_medium(),
                        align_x: Horizontal::Left.into(),
                        align_y: Vertical::Center,
                        ..canvas::Text::default()
                    });
                }
            }
        }

        if focused && !self.compact {
            frame.fill_text(canvas::Text {
                content: format!("Focus {n}/{total_n} active"),
                position: Point::new(8.0, h - 10.0),
                color: self.text_muted,
                size: iced::Pixels(8.5),
                font: font_medium(),
                align_x: Horizontal::Left.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });
        }

        // 6. One-shot Carrier Bees ONLY for currently in-flight messages (0.0 <= t <= 1.0)
        for (idx, vis_from, vis_to, _edge_col, t) in active_flights {
            let p0 = vis_from.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            let p2 = vis_to.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            let ctrl = bezier_control_point(p0, p2, idx);

            for step in 1..=3 {
                let tb = (t - step as f32 * 0.045).clamp(0.0, 1.0);
                let bp = quad_bezier(p0, ctrl, p2, tb);
                let alpha = 0.52 - step as f32 * 0.13;
                let r = (2.8 - step as f32 * 0.55).max(0.8);
                frame.fill(&Path::circle(bp, r), Color { a: alpha, ..honey_gold });
            }

            let pos = quad_bezier(p0, ctrl, p2, t);
            let dir = quad_bezier_tangent(p0, ctrl, p2, t);
            let heading = dir.y.atan2(dir.x);
            let scale = if self.compact { 0.85 } else { 1.08 };
            draw_bee(&mut frame, pos, heading, self.phase + idx as f32 * 1.7, scale, false, false);
        }

        // 7. Queen Bee hovering over the Central Hive Hub (with tiny golden crown!)
        let qx = center.x + (self.phase * 1.1).cos() * 5.5;
        let qy = center.y - hub_r * 0.42 + (self.phase * 2.2).sin() * 3.0;
        let q_heading = (self.phase * 1.1).sin() * -0.25;
        draw_bee(
            &mut frame,
            Point::new(qx, qy),
            q_heading,
            self.phase * 0.9,
            if self.compact { 0.95 } else { 1.18 },
            true,
            false,
        );

        vec![frame.into_geometry()]
    }
}

/// Draw a vector bee with golden-striped body, flapping (or folded sleeping) wings, antennae, and optional Queen crown.
fn draw_bee(
    frame: &mut canvas::Frame,
    pos: Point,
    heading: f32,
    anim_t: f32,
    scale: f32,
    is_queen: bool,
    sleeping: bool,
) {
    frame.with_save(|frame| {
        frame.translate(iced::Vector::new(pos.x, pos.y));
        frame.rotate(heading);

        let body_rx = 6.2 * scale;
        let body_ry = 4.0 * scale;

        // Wings: fast flapping when awake, tucked/still when sleeping
        let flap = if sleeping {
            -0.35
        } else {
            (anim_t * 22.0).sin() * 0.45
        };
        let wing_col = Color::from_rgba8(0xE8, 0xF7, 0xFF, if sleeping { 0.42 } else { 0.72 });
        let wing_stroke = Color::from_rgba8(0xB8, 0xDF, 0xFF, if sleeping { 0.35 } else { 0.55 });

        for sign in [-1.0_f32, 1.0_f32] {
            frame.with_save(|wf| {
                wf.translate(iced::Vector::new(-0.5 * scale, sign * 2.0 * scale));
                wf.rotate(sign * (if sleeping { 0.3 } else { 0.65 + flap }));
                let wing = ellipse_path(
                    0.0,
                    sign * (if sleeping { 1.8 } else { 3.0 }) * scale,
                    2.2 * scale,
                    (if sleeping { 3.2 } else { 4.4 }) * scale,
                );
                wf.fill(&wing, wing_col);
                wf.stroke(
                    &wing,
                    Stroke {
                        style: canvas::Style::Solid(wing_stroke),
                        width: 0.7 * scale,
                        ..Stroke::default()
                    },
                );
            });
        }

        // Tiny stinger at tail
        let stinger = Path::new(|b| {
            b.move_to(Point::new(-body_rx, 0.0));
            b.line_to(Point::new(-body_rx - 2.6 * scale, 0.0));
        });
        frame.stroke(
            &stinger,
            Stroke {
                style: canvas::Style::Solid(Color::from_rgb8(0x2B, 0x1D, 0x0E)),
                width: 1.2 * scale,
                line_cap: LineCap::Round,
                ..Stroke::default()
            },
        );

        // Golden-yellow oval body (slightly softer tone when sleeping)
        let body = ellipse_path(0.0, 0.0, body_rx, body_ry);
        frame.fill(
            &body,
            if sleeping {
                Color::from_rgb8(0xD9, 0xA8, 0x3A)
            } else {
                Color::from_rgb8(0xF8, 0xC4, 0x2F)
            },
        );

        // 2 crisp dark brown-black bee stripes
        let stripe_col = Color::from_rgb8(0x23, 0x18, 0x0C);
        for sx in [-2.2 * scale, 1.2 * scale] {
            let stripe = Path::new(|b| {
                b.move_to(Point::new(sx, -body_ry * 0.92));
                b.line_to(Point::new(sx, body_ry * 0.92));
            });
            frame.stroke(
                &stripe,
                Stroke {
                    style: canvas::Style::Solid(stripe_col),
                    width: 1.8 * scale,
                    line_cap: LineCap::Butt,
                    ..Stroke::default()
                },
            );
        }

        // Body outline
        frame.stroke(
            &body,
            Stroke {
                style: canvas::Style::Solid(stripe_col),
                width: 0.9 * scale,
                ..Stroke::default()
            },
        );

        // Head
        let head_pt = Point::new(body_rx * 0.92, 0.0);
        frame.fill(&Path::circle(head_pt, 2.3 * scale), stripe_col);

        // Antennae
        let ant = Path::new(|b| {
            b.move_to(Point::new(head_pt.x + scale, -scale));
            b.line_to(Point::new(head_pt.x + 3.4 * scale, -2.8 * scale));
            b.move_to(Point::new(head_pt.x + scale, scale));
            b.line_to(Point::new(head_pt.x + 3.4 * scale, 2.8 * scale));
        });
        frame.stroke(
            &ant,
            Stroke {
                style: canvas::Style::Solid(stripe_col),
                width: 0.8 * scale,
                line_cap: LineCap::Round,
                ..Stroke::default()
            },
        );

        // Optional golden Queen crown
        if is_queen {
            let crown = Path::new(|b| {
                let cx = head_pt.x - 0.5 * scale;
                let cy = -2.6 * scale;
                b.move_to(Point::new(cx - 2.4 * scale, cy));
                b.line_to(Point::new(cx - 2.0 * scale, cy - 3.0 * scale));
                b.line_to(Point::new(cx, cy - 1.3 * scale));
                b.line_to(Point::new(cx + 2.0 * scale, cy - 3.0 * scale));
                b.line_to(Point::new(cx + 2.4 * scale, cy));
                b.close();
            });
            frame.fill(&crown, Color::from_rgb8(0xFF, 0xDF, 0x5D));
        }
    });
}

fn draw_honeycomb_grid(frame: &mut canvas::Frame, w: f32, h: f32, phase: f32, border: Color) {
    let r = 18.0_f32;
    let dx = r * 1.5;
    let dy = r * 3.0_f32.sqrt();
    let cols = (w / dx) as i32 + 2;
    let rows = (h / dy) as i32 + 2;
    let shimmer = 0.06 + 0.03 * (phase * 1.1).sin();
    let stroke_col = Color {
        r: (border.r * 0.5 + 0.96 * 0.5),
        g: (border.g * 0.5 + 0.72 * 0.5),
        b: (border.b * 0.5 + 0.18 * 0.5),
        a: shimmer,
    };

    for col in 0..cols {
        for row in 0..rows {
            let cx = col as f32 * dx;
            let cy = row as f32 * dy + if col % 2 == 1 { dy * 0.5 } else { 0.0 };
            let hex = hex_path(Point::new(cx, cy), r - 1.0);
            frame.stroke(
                &hex,
                Stroke {
                    style: canvas::Style::Solid(stroke_col),
                    width: 0.8,
                    ..Stroke::default()
                },
            );
        }
    }
}

/// Per-agent swimlane activity timeline (`iced::widget::Canvas`).
pub struct SwarmTimelineCanvas<'a> {
    pub snap: &'a SwarmSnapshot,
    pub phase: f32,
    pub replay_cursor: Option<f32>,
    pub bg_card: Color,
    pub border: Color,
    pub text_primary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub success: Color,
    pub danger: Color,
}

impl<Message> canvas::Program<Message> for SwarmTimelineCanvas<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let w = bounds.width.max(1.0);
        let h = bounds.height.max(1.0);
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), self.bg_card);

        let members = &self.snap.members;
        if members.is_empty() {
            frame.fill_text(canvas::Text {
                content: "No agent activity yet".to_string(),
                position: Point::new(w * 0.5, h * 0.5),
                color: self.text_muted,
                size: iced::Pixels(11.0),
                align_x: Horizontal::Center.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });
            return vec![frame.into_geometry()];
        }

        let label_w = 88.0_f32;
        let pad_r = 16.0_f32;
        let pad_t = 18.0_f32;
        let track_w = (w - label_w - pad_r).max(40.0);
        let max_rows = ((h - pad_t - 8.0) / 21.0).floor().max(1.0) as usize;
        let mut sorted_members: Vec<&SwarmMember> = members.iter().collect();
        sorted_members.sort_by(|a, b| {
            usize::from(b.state == "working")
                .cmp(&usize::from(a.state == "working"))
                .then_with(|| b.last_post_seq.cmp(&a.last_post_seq))
                .then_with(|| b.wake_count.cmp(&a.wake_count))
                .then_with(|| a.name.cmp(&b.name))
        });
        sorted_members.truncate(max_rows);
        let row_h = ((h - pad_t - 8.0) / sorted_members.len().max(1) as f32).clamp(20.0, 30.0);

        let max_seq = self
            .snap
            .head_seq
            .max(self.snap.messages.last().map(|m| m.seq).unwrap_or(1))
            .max(1) as f32;

        // Vertical grid ticks (#1, mid, #head)
        for (frac, label) in [
            (0.0_f32, "#1".to_string()),
            (0.5_f32, format!("#{}", ((max_seq * 0.5).round() as usize).max(1))),
            (1.0_f32, format!("#{}", max_seq as usize)),
        ] {
            let x = label_w + frac * track_w;
            let line = Path::line(Point::new(x, pad_t - 2.0), Point::new(x, h - 6.0));
            frame.stroke(
                &line,
                Stroke {
                    style: canvas::Style::Solid(Color { a: 0.25, ..self.border }),
                    width: 1.0,
                    ..Stroke::default()
                },
            );
            frame.fill_text(canvas::Text {
                content: label,
                position: Point::new(x, 8.0),
                color: self.text_muted,
                size: iced::Pixels(9.0),
                align_x: Horizontal::Center.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });
        }

        let honey_gold = Color::from_rgb8(0xF5, 0xB8, 0x2E);

        for (i, m) in sorted_members.into_iter().enumerate() {
            let cy = pad_t + i as f32 * row_h + row_h * 0.5;
            let pcol = profile_color(&m.profile);
            let scol = state_color(&m.state, self.accent, self.success, self.danger, self.text_muted);

            // Profile color dot + @name
            frame.fill(&Path::circle(Point::new(10.0, cy), 3.4), pcol);
            frame.fill_text(canvas::Text {
                content: format!("@{}", truncate_label(&m.name, 9)),
                position: Point::new(18.0, cy),
                color: self.text_primary,
                size: iced::Pixels(10.0),
                font: font_medium(),
                align_x: Horizontal::Left.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });

            // Swimlane baseline
            let rail = Path::line(Point::new(label_w, cy), Point::new(label_w + track_w, cy));
            frame.stroke(
                &rail,
                Stroke {
                    style: canvas::Style::Solid(Color { a: 0.28, ..self.border }),
                    width: 2.0,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                },
            );

            // Active span bar from first message/mention to last activity
            let mut min_seq: Option<usize> = None;
            let mut max_agent_seq: Option<usize> = None;
            let lname = m.name.to_lowercase();

            for msg in &self.snap.messages {
                let is_author = msg.author.to_lowercase() == lname;
                let is_mentioned = msg.mentions.iter().any(|t| t.to_lowercase() == lname);
                if is_author || is_mentioned {
                    min_seq = Some(min_seq.map_or(msg.seq, |cur| cur.min(msg.seq)));
                    max_agent_seq = Some(max_agent_seq.map_or(msg.seq, |cur| cur.max(msg.seq)));
                }
            }

            if let (Some(s0), Some(s1)) = (min_seq, max_agent_seq) {
                let x0 = label_w + ((s0.saturating_sub(1) as f32) / max_seq).clamp(0.0, 1.0) * track_w;
                let x1 = if m.state == "working" && self.replay_cursor.is_none() {
                    label_w + track_w
                } else {
                    label_w + ((s1 as f32) / max_seq).clamp(0.0, 1.0) * track_w
                };
                let bar_w = (x1 - x0).max(6.0);
                frame.fill_rectangle(
                    Point::new(x0, cy - 3.5),
                    Size::new(bar_w, 7.0),
                    Color { a: 0.35, ..pcol },
                );
            }

            // Plot message circles and mention/wake diamonds
            for msg in &self.snap.messages {
                let x = label_w + ((msg.seq as f32) / max_seq).clamp(0.0, 1.0) * track_w;
                if msg.author.to_lowercase() == lname {
                    frame.fill(&Path::circle(Point::new(x, cy), 4.0), pcol);
                } else if msg.mentions.iter().any(|t| t.to_lowercase() == lname) {
                    let diamond = Path::new(|b| {
                        let r = 3.8;
                        b.move_to(Point::new(x, cy - r));
                        b.line_to(Point::new(x + r, cy));
                        b.line_to(Point::new(x, cy + r));
                        b.line_to(Point::new(x - r, cy));
                        b.close();
                    });
                    frame.fill(&diamond, honey_gold);
                }
            }

            // Pulsing live tip if working
            if m.state == "working" && self.replay_cursor.is_none() {
                let pulse = 0.5 + 0.5 * (self.phase * 4.0 + i as f32).sin();
                frame.fill(
                    &Path::circle(Point::new(label_w + track_w, cy), 3.0 + pulse * 2.0),
                    Color { a: 0.5 + 0.4 * pulse, ..scol },
                );
            }
        }

        // Playhead line (sweeps during Replay, right edge in Live mode)
        let play_frac = self
            .replay_cursor
            .map(|rc| (rc / max_seq).clamp(0.0, 1.0))
            .unwrap_or(1.0);
        let now_x = label_w + play_frac * track_w;
        let playhead = Path::line(Point::new(now_x, pad_t - 2.0), Point::new(now_x, h - 6.0));
        frame.stroke(
            &playhead,
            Stroke {
                style: canvas::Style::Solid(Color { a: 0.78, ..honey_gold }),
                width: if self.replay_cursor.is_some() { 1.8 } else { 1.2 },
                ..Stroke::default()
            },
        );

        vec![frame.into_geometry()]
    }
}

fn hex_path(center: Point, r: f32) -> Path {
    Path::new(|b| {
        for i in 0..6 {
            let angle = PI / 6.0 + (i as f32) * (PI / 3.0);
            let pt = Point::new(center.x + r * angle.cos(), center.y + r * angle.sin());
            if i == 0 {
                b.move_to(pt);
            } else {
                b.line_to(pt);
            }
        }
        b.close();
    })
}

fn ellipse_path(cx: f32, cy: f32, rx: f32, ry: f32) -> Path {
    const SEGMENTS: usize = 36;
    Path::new(|b| {
        for i in 0..=SEGMENTS {
            let a = TAU * (i as f32) / (SEGMENTS as f32);
            let p = Point::new(cx + rx * a.cos(), cy + ry * a.sin());
            if i == 0 {
                b.move_to(p);
            } else {
                b.line_to(p);
            }
        }
        b.close();
    })
}

fn bezier_control_point(p0: Point, p2: Point, seed: usize) -> Point {
    let mid = Point::new((p0.x + p2.x) * 0.5, (p0.y + p2.y) * 0.5);
    let dx = p2.x - p0.x;
    let dy = p2.y - p0.y;
    let len = dx.hypot(dy).max(1.0);
    let sign = if seed.is_multiple_of(2) { 1.0 } else { -1.0 };
    let bend = (len * 0.22).clamp(14.0, 42.0) * sign;
    Point::new(mid.x - (dy / len) * bend, mid.y + (dx / len) * bend)
}

fn quad_bezier(p0: Point, p1: Point, p2: Point, t: f32) -> Point {
    let u = 1.0 - t;
    Point::new(
        u * u * p0.x + 2.0 * u * t * p1.x + t * t * p2.x,
        u * u * p0.y + 2.0 * u * t * p1.y + t * t * p2.y,
    )
}

fn quad_bezier_tangent(p0: Point, p1: Point, p2: Point, t: f32) -> Point {
    let u = 1.0 - t;
    Point::new(
        2.0 * u * (p1.x - p0.x) + 2.0 * t * (p2.x - p1.x),
        2.0 * u * (p1.y - p0.y) + 2.0 * t * (p2.y - p1.y),
    )
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_snapshot_has_multi_account_agents_and_edges() {
        let snap = build_demo_snapshot(1.5);
        assert_eq!(snap.swarm_id, "demo-hive-134");
        assert_eq!(snap.members.len(), 5);
        assert_eq!(snap.profile_slots.len(), 4);
        let edges = extract_edges(&snap);
        assert!(edges.len() >= 8);
    }

    #[test]
    fn profile_colors_distinguish_primary_accounts() {
        let c1 = profile_color("default");
        let c2 = profile_color("2");
        let c3 = profile_color("3");
        let c4 = profile_color("4");
        assert_eq!(c1, profile_color("1"));
        assert_ne!(c1, c2);
        assert_ne!(c2, c3);
        assert_ne!(c3, c4);
    }
}
