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

/// Smooth cubic ease-in-out for organic bee acceleration & landing.
#[inline]
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) * 0.5
    }
}

/// Elastic ease-out-back for cell sprouting / blooming from the Hive.
#[inline]
pub fn ease_out_back(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    let c1 = 1.55_f32;
    let c3 = c1 + 1.0;
    1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
}

/// Adaptive replay / MP4 video duration in seconds so both short 9-message demos
/// and long 600+ message swarms play smoothly and remain watchable.
pub fn replay_duration_secs(max_seq: f32) -> f32 {
    let m = max_seq.max(1.0);
    if m <= 20.0 {
        (m * 1.15 + 2.0).clamp(8.0, 25.0)
    } else if m <= 120.0 {
        25.0 + ((m - 20.0) / 100.0) * 15.0
    } else {
        (40.0 + ((m - 120.0).ln_1p() * 2.4)).clamp(40.0, 56.0)
    }
}

/// Linear RGB blend between two `iced::Color` values (preserving alpha from `a`).
#[inline]
pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let k = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * k,
        g: a.g + (b.g - a.g) * k,
        b: a.b + (b.b - a.b) * k,
        a: a.a,
    }
}

/// Weathered aged-wax tint that inactive cells desaturate toward as they wither.
pub const WITHERED_WAX: Color = Color {
    r: 0.56,
    g: 0.51,
    b: 0.45,
    a: 1.0,
};

/// Lifecycle & organic aging state of a single swarm member at a given Live or Replay point.
#[derive(Debug, Clone, Copy)]
pub struct MemberLifecycle {
    /// Earliest message seq where this agent posted or was `@mentioned`.
    pub first_seen_seq: Option<usize>,
    /// Most recent message seq <= current cursor where this agent posted or was `@mentioned`.
    pub last_seen_seq: Option<usize>,
    /// Whether the agent has appeared yet (in Replay/MP4, strictly chronological!).
    pub is_born: bool,
    /// Smooth `0.0..=1.0` bloom-in progress when the agent first appears.
    pub birth_t: f32,
    /// Organic vitality in `0.0..=1.0`:
    /// - `1.0` = active/fresh
    /// - `0.45..0.99` = resting
    /// - `0.15..0.45` = withering (desaturating, shrinking, hairline wax cracks)
    /// - `0.0..0.15` = deeply withered husk / dissolved
    pub vitality: f32,
    /// `0.0..=1.0` re-bloom wave if woken after previously withering.
    pub rebloom_t: f32,
}

/// Compute chronological birth and organic withering state for every member in `snap`.
/// Shared by Live Hive, Replay Hive, Timeline, and 1080p MP4 Export so all views agree.
pub fn compute_member_lifecycles(
    snap: &SwarmSnapshot,
    replay_cursor: Option<f32>,
) -> Vec<MemberLifecycle> {
    let n = snap.members.len();
    if n == 0 {
        return Vec::new();
    }

    let mut name_to_idx: HashMap<String, usize> = HashMap::with_capacity(n);
    for (i, m) in snap.members.iter().enumerate() {
        name_to_idx.insert(m.name.to_lowercase(), i);
    }

    let head_seq = snap
        .head_seq
        .max(snap.messages.last().map(|m| m.seq).unwrap_or(1))
        .max(1);
    let cursor_f = replay_cursor.unwrap_or(head_seq as f32);
    let wither_window = (head_seq as f32 * 0.16).clamp(14.0, 65.0);

    let mut first_seen: Vec<Option<usize>> = vec![None; n];
    let mut last_seen: Vec<Option<usize>> = vec![None; n];
    let mut prev_seen: Vec<Option<usize>> = vec![None; n];

    for msg in &snap.messages {
        let mut mark = |idx: usize, seq: usize| {
            first_seen[idx] = Some(first_seen[idx].map_or(seq, |cur| cur.min(seq)));
            if replay_cursor.is_none() || (seq as f32) <= cursor_f + 0.15 {
                if let Some(prev) = last_seen[idx]
                    && seq > prev
                {
                    prev_seen[idx] = Some(prev);
                }
                last_seen[idx] = Some(last_seen[idx].map_or(seq, |cur| cur.max(seq)));
            }
        };

        if let Some(&fi) = name_to_idx.get(&msg.author.to_lowercase()) {
            mark(fi, msg.seq);
        }
        for target in &msg.mentions {
            if let Some(&ti) = name_to_idx.get(&target.to_lowercase()) {
                mark(ti, msg.seq);
            }
        }
    }

    let mut out = Vec::with_capacity(n);
    for (i, m) in snap.members.iter().enumerate() {
        let fs = first_seen[i];
        let ls = last_seen[i].or_else(|| {
            if replay_cursor.is_none() && m.last_post_seq > 0 {
                Some(m.last_post_seq)
            } else {
                None
            }
        });

        let (is_born, birth_t) = if let Some(rc) = replay_cursor {
            if let Some(s0) = fs {
                // Agents appear right as their first message/mention starts flying!
                let birth_start = (s0 as f32 - 0.85).max(0.0);
                if rc >= birth_start {
                    let bt = ((rc - birth_start) / 0.95).clamp(0.0, 1.0);
                    (true, bt)
                } else {
                    (false, 0.0)
                }
            } else {
                // Never participated in any message -> stays hidden in chronological Replay/MP4
                (false, 0.0)
            }
        } else {
            (true, 1.0)
        };

        let idle_seqs = if !is_born || (replay_cursor.is_none() && m.state == "working") {
            0.0
        } else if let Some(last) = ls {
            (cursor_f - last as f32).max(0.0)
        } else if let Some(s0) = fs {
            (cursor_f - s0 as f32).max(0.0)
        } else {
            // Registered member with zero messages in Live mode -> gradually withered
            wither_window * 0.9
        };

        let vitality = if !is_born {
            0.0
        } else if idle_seqs <= 2.5 {
            1.0
        } else {
            let norm = (idle_seqs - 2.5) / wither_window;
            if norm >= 1.45 {
                0.04
            } else {
                (1.0 - (norm / 1.45).clamp(0.0, 1.0).powf(0.82)).clamp(0.04, 1.0)
            }
        };

        // Detect re-bloom: agent woke up after a long dormant gap
        let rebloom_t = if is_born
            && let (Some(last), Some(prev)) = (ls, prev_seen[i])
            && (last.saturating_sub(prev) as f32) >= wither_window * 0.45
        {
            let since_wake = cursor_f - last as f32;
            if (0.0..=1.8).contains(&since_wake) {
                (since_wake / 1.8).clamp(0.0, 1.0)
            } else {
                0.0
            }
        } else {
            0.0
        };

        out.push(MemberLifecycle {
            first_seen_seq: fs,
            last_seen_seq: ls,
            is_born,
            birth_t,
            vitality,
            rebloom_t,
        });
    }

    out
}

/// Command hierarchy rank for a swarm member:
/// - `3`: Primary Boss / Coordinator / Orchestrator
/// - `2`: Lead / Master / Architect / Integrator
/// - `0`: Regular worker
pub fn coordinator_rank(m: &SwarmMember) -> u8 {
    let lname = m.name.trim().to_lowercase();
    let lrole = m.role.trim().to_lowercase();
    if matches!(
        lname.as_str(),
        "coordinator" | "boss" | "queen" | "queen-1" | "orchestrator" | "chief" | "commander" | "director"
    ) || lname.starts_with("coordinator")
        || lname.starts_with("queen")
        || lname.starts_with("boss")
        || lname.starts_with("orchestrator")
        || lrole.contains("orchestrat")
        || lrole.contains("coordinat")
        || lrole.contains("руковод")
        || lrole.contains("начальник")
        || lrole.contains("координат")
        || lrole.contains("директор")
    {
        return 3;
    }
    if lname.contains("lead")
        || lname.contains("master")
        || lname.contains("chief")
        || lname.contains("integrator")
        || lname.contains("architect")
        || lname.contains("supervisor")
        || lrole.contains("lead")
        || lrole.contains("master")
        || lrole.contains("лид")
        || lrole.contains("архитектор")
        || lrole.contains("architect")
        || lrole.contains("интегратор")
        || lrole.contains("главн")
        || lrole.contains("supervisor")
        || lrole.contains("manager")
        || lrole.contains("менеджер")
    {
        return 2;
    }
    0
}

/// Returns true if this swarm member is a Lead, Coordinator, or Boss.
pub fn is_lead_member(m: &SwarmMember) -> bool {
    coordinator_rank(m) >= 2
}

/// Find the primary Boss / Coordinator member index so they sit in the central HIVE hub
/// and all dispatches/spawns radiate directly out of HIVE.
/// If no explicit coordinator exists, promotes the highest-ranked Lead (e.g. Synthesis Lead).
pub fn find_coordinator_idx(snap: &SwarmSnapshot) -> Option<usize> {
    if let Some(i) = snap.members.iter().position(|m| {
        let l = m.name.trim().to_lowercase();
        l == "coordinator" || l == "queen-1" || l == "boss" || l == "orchestrator"
    }) {
        return Some(i);
    }
    if let Some(i) = snap.members.iter().position(|m| coordinator_rank(m) >= 3) {
        return Some(i);
    }
    snap.members.iter().position(|m| coordinator_rank(m) >= 2)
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
            text: "Replay scrubber and 1080p MP4 video exporter verified.".into(),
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
            text: "Organic withering + chronological bloom & Queen Bee animation tuned at 30 FPS."
                .into(),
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
                line: "Event-driven bees, withering & 1080p replay across profiles 1, 2, 3, 4"
                    .into(),
            }),
            tasks,
            threads: vec![
                SwarmPlanThread {
                    id: "t1".into(),
                    title: "Hive Canvas & Bees".into(),
                    goal: "One-shot flights + organic withering + wake bursts".into(),
                    now: "Bees fly once per message & inactive cells gently wither".into(),
                    state: "active".into(),
                    tasks: vec![
                        "Event-driven carrier flights".into(),
                        "Organic withering & re-bloom".into(),
                    ],
                },
                SwarmPlanThread {
                    id: "t2".into(),
                    title: "Replay & 1080p MP4 Export".into(),
                    goal: "Chronological appearance + Full HD long timeline".into(),
                    now: "Ready to replay or export 1080p MP4".into(),
                    state: "active".into(),
                    tasks: vec![
                        "Chronological Replay".into(),
                        "1080p ffmpeg MP4 export".into(),
                    ],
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
/// - Carrier bees fly **once** per message along cubic-eased Bézier curves with 5-droplet
///   pollen trails, departure flashes, and arrival pollen bursts.
/// - In Replay, agents appear **strictly in chronological order** (`first_seen_seq`), blooming
///   outward from the HIVE with a golden sprout ring.
/// - Inactive agents gradually **wither** ("увядание"): wax desaturates, hex shrinks, subtle
///   hairline cracks appear, bee & label fade away — and re-bloom with a double golden ripple
///   if woken again later.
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

        // 1. Dark/light backdrop + living radial-shimmer golden honeycomb grid
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), self.bg_card);
        draw_honeycomb_grid(&mut frame, w, h, center, self.phase, self.border);

        let honey_gold = Color::from_rgb8(0xF5, 0xB8, 0x2E);
        let honey_glow = Color::from_rgba8(0xF5, 0xB8, 0x2E, 0.16);

        // 2. Compute shared lifecycle (chronological birth + organic withering)
        let all_members: &[SwarmMember] = self.snap.map(|s| s.members.as_slice()).unwrap_or(&[]);
        let total_n = all_members.len();
        let lifecycles = self
            .snap
            .map(|s| compute_member_lifecycles(s, self.replay_cursor))
            .unwrap_or_default();
        let ref_seq = self
            .replay_cursor
            .map(|c| c.ceil() as usize)
            .unwrap_or_else(|| self.snap.map(|s| s.head_seq).unwrap_or(1))
            .max(1);
        let edges = self.snap.map(extract_edges).unwrap_or_default();

        // Anchor the Boss / Coordinator directly in the central HIVE hub so every
        // dispatch & agent spawn radiates directly out of HIVE!
        let coord_idx = self.snap.and_then(find_coordinator_idx);
        let worker_total = total_n.saturating_sub(usize::from(coord_idx.is_some()));

        // Build chronological / active visible worker list (excluding Boss who sits in HIVE):
        let focus_cap = if self.compact { 10 } else { 14 };
        let (visible_indices, focused, born_count) = if self.replay_cursor.is_some() {
            let mut born: Vec<usize> = (0..total_n)
                .filter(|&i| Some(i) != coord_idx && lifecycles[i].is_born)
                .collect();
            let born_total = born.len();
            born.sort_by_key(|&i| (lifecycles[i].first_seen_seq.unwrap_or(usize::MAX), i));
            if !self.show_all_members && born.len() > focus_cap {
                let mut by_vit = born.clone();
                by_vit.sort_by(|&a, &b| {
                    lifecycles[b]
                        .vitality
                        .total_cmp(&lifecycles[a].vitality)
                        .then_with(|| lifecycles[b].last_seen_seq.cmp(&lifecycles[a].last_seen_seq))
                });
                let keep: std::collections::HashSet<usize> =
                    by_vit.into_iter().take(focus_cap).collect();
                born.retain(|i| keep.contains(i));
                (born, true, born_total)
            } else {
                (born, false, born_total)
            }
        } else {
            let mut ranked: Vec<usize> = (0..total_n).filter(|&i| Some(i) != coord_idx).collect();
            ranked.sort_by(|&a, &b| {
                let ma = &all_members[a];
                let mb = &all_members[b];
                // Prioritize additional Leads/Officers into the innermost ring closest to HIVE!
                let la = coordinator_rank(ma);
                let lb = coordinator_rank(mb);
                let wa = usize::from(ma.state == "working");
                let wb = usize::from(mb.state == "working");
                lb.cmp(&la)
                    .then_with(|| wb.cmp(&wa))
                    .then_with(|| lifecycles[b].vitality.total_cmp(&lifecycles[a].vitality))
                    .then_with(|| lifecycles[b].last_seen_seq.cmp(&lifecycles[a].last_seen_seq))
                    .then_with(|| mb.wake_count.cmp(&ma.wake_count))
                    .then_with(|| ma.name.cmp(&mb.name))
            });
            let is_focused = !self.show_all_members && worker_total > focus_cap;
            if is_focused {
                ranked.truncate(focus_cap);
            }
            (ranked, is_focused, worker_total)
        };

        let n = visible_indices.len();
        let mut orig_to_vis: HashMap<usize, usize> = HashMap::with_capacity(n);
        for (vis_i, &orig_i) in visible_indices.iter().enumerate() {
            orig_to_vis.insert(orig_i, vis_i);
        }

        // Organic Honeycomb Cluster layout:
        // - Up to 6 hottest/earliest cells form a cozy inner hexagonal ring right around HIVE
        // - Next 8..10 cells form a staggered middle honeycomb ring (so there's no hollow empty ring!)
        // - Remaining cells (in All mode) sit on the outer dormant rim as compact mini-hexes
        let multi_tier = !self.compact && n >= 7;
        let two_ring = n > 14;
        let core_ring_count = if multi_tier { 6.min(n) } else { n };
        let mid_ring_count = if multi_tier {
            (n.saturating_sub(core_ring_count)).min(if two_ring { 8 } else { 10 })
        } else {
            0
        };
        let outer_count = n.saturating_sub(core_ring_count + mid_ring_count);
        let dense = n > 10;
        let hub_r = if self.compact {
            19.0
        } else if two_ring {
            21.0
        } else if dense {
            23.0
        } else {
            26.0
        };
        let node_r = if self.compact {
            15.0
        } else if two_ring {
            14.5
        } else if dense {
            16.5
        } else {
            21.0
        };
        let core_rx = (w * if multi_tier { 0.21 } else { 0.34 }).max(hub_r + node_r + 18.0);
        let core_ry = (h * if multi_tier { 0.22 } else { 0.34 }).max(hub_r + node_r + 15.0);
        let mid_rx = (w * if two_ring { 0.35 } else { 0.39 }).max(core_rx + node_r * 2.1);
        let mid_ry = (h * if two_ring { 0.34 } else { 0.38 }).max(core_ry + node_r * 1.9);
        let outer_rx = (w * 0.46).max(mid_rx + 22.0);
        let outer_ry = (h * 0.45).max(mid_ry + 20.0);

        // Compute node positions (with smooth spring bloom-out from HIVE during birth
        // and subtle outward drift as cells wither)
        let mut node_pts = Vec::with_capacity(n);
        let mut is_outer_ring = Vec::with_capacity(n);
        for (i, &orig_i) in visible_indices.iter().enumerate() {
            let lc = lifecycles[orig_i];
            let (target_x, target_y, outer) = if i < core_ring_count {
                let angle = -PI * 0.5 + TAU * (i as f32) / (core_ring_count.max(1) as f32);
                let drift = 1.0 + (1.0 - lc.vitality) * 0.07;
                (
                    center.x + core_rx * drift * angle.cos(),
                    center.y + core_ry * drift * angle.sin(),
                    false,
                )
            } else if i < core_ring_count + mid_ring_count {
                let mi = i - core_ring_count;
                // Stagger half a step so middle-ring hexes nestle cleanly between inner-ring hexes!
                let stagger = PI / (mid_ring_count.max(1) as f32);
                let angle = -PI * 0.5 + stagger + TAU * (mi as f32) / (mid_ring_count.max(1) as f32);
                let drift = 1.0 + (1.0 - lc.vitality) * 0.06;
                (
                    center.x + mid_rx * drift * angle.cos(),
                    center.y + mid_ry * drift * angle.sin(),
                    false,
                )
            } else {
                let oi = i - core_ring_count - mid_ring_count;
                let angle = -PI * 0.5 + TAU * (oi as f32) / (outer_count.max(1) as f32);
                (
                    center.x + outer_rx * angle.cos(),
                    center.y + outer_ry * angle.sin(),
                    true,
                )
            };

            let bloom = ease_out_back(lc.birth_t);
            let px = center.x + (target_x - center.x) * bloom;
            let py = center.y + (target_y - center.y) * bloom;
            node_pts.push(Point::new(px, py));
            is_outer_ring.push(outer);
        }

        // Subtle honeycomb orbital guide rings + warm core ambient glow
        frame.fill(
            &Path::circle(center, (core_rx.min(core_ry) * 0.85).max(hub_r * 1.8)),
            Color { a: 0.045, ..honey_gold },
        );
        if n > 0 {
            let core_ring = ellipse_path(center.x, center.y, core_rx, core_ry);
            frame.stroke(
                &core_ring,
                Stroke {
                    style: canvas::Style::Solid(Color { a: 0.22, ..self.border }),
                    width: 1.0,
                    ..Stroke::default()
                },
            );
            if mid_ring_count > 0 {
                let mid_ring = ellipse_path(center.x, center.y, mid_rx, mid_ry);
                frame.stroke(
                    &mid_ring,
                    Stroke {
                        style: canvas::Style::Solid(Color { a: 0.16, ..self.border }),
                        width: 1.0,
                        ..Stroke::default()
                    },
                );
            }
            if outer_count > 0 {
                let outer_ring = ellipse_path(center.x, center.y, outer_rx, outer_ry);
                frame.stroke(
                    &outer_ring,
                    Stroke {
                        style: canvas::Style::Solid(Color { a: 0.12, ..self.border }),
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
        let mut departure_flash = vec![0.0_f32; n];
        type EdgeKey = (Option<usize>, Option<usize>);
        type EdgeStats = (usize, usize, Color, usize);
        let mut past_edges: HashMap<EdgeKey, EdgeStats> = HashMap::new();

        for (idx, edge) in edges.iter().enumerate() {
            // Map Boss / Coordinator edges directly to the central HIVE hub (`None`)!
            let vis_from = match edge.from_idx {
                Some(fi) if Some(fi) == coord_idx => None,
                Some(fi) => match orig_to_vis.get(&fi).copied() {
                    Some(v) => Some(v),
                    None => continue,
                },
                None => None,
            };
            let vis_to = match edge.to_idx {
                Some(ti) if Some(ti) == coord_idx => None,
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
                if let Some(fi) = vis_from
                    && raw <= 1.35
                {
                    replay_awake[fi] = true;
                    if raw <= 0.28 {
                        departure_flash[fi] = departure_flash[fi].max(1.0 - raw / 0.28);
                    }
                }
                if let Some(ti) = vis_to
                    && (0.85..=2.2).contains(&raw)
                {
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
            if is_flying
                && let Some(t) = flight_t
                && t <= 0.24
                && let Some(fi) = vis_from
            {
                departure_flash[fi] = departure_flash[fi].max(1.0 - t / 0.24);
            }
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

        // Draw top-24 aggregated past connections (faded by recency & endpoint vitality!)
        let mut sorted_past: Vec<_> = past_edges.into_iter().collect();
        sorted_past.sort_by(|a, b| b.1.1.cmp(&a.1.1).then_with(|| b.1.0.cmp(&a.1.0)));
        for ((from_idx, to_idx), (count, last_seq, edge_col, curve_idx)) in
            sorted_past.into_iter().take(24)
        {
            let p0 = from_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            let p2 = to_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            let v_from = from_idx
                .map(|i| lifecycles[visible_indices[i]].vitality)
                .unwrap_or(1.0);
            let v_to = to_idx
                .map(|i| lifecycles[visible_indices[i]].vitality)
                .unwrap_or(1.0);
            let end_vit = (v_from.max(v_to)).clamp(0.15, 1.0);
            let ctrl = bezier_control_point(p0, p2, curve_idx);
            let arc = Path::new(|b| {
                b.move_to(p0);
                b.quadratic_curve_to(ctrl, p2);
            });
            let age = ref_seq.saturating_sub(last_seq) as f32;
            let recency = (1.0 - (age / 45.0).min(0.72)).clamp(0.22, 1.0);
            let freq_boost = ((count as f32).ln_1p() * 0.10).min(0.20);
            let alpha = ((0.18 * recency + freq_boost) * end_vit).clamp(0.06, 0.44);
            let width = ((if self.compact { 1.0 } else { 1.2 }) + (count as f32).ln_1p() * 0.35)
                .min(if self.compact { 2.0 } else { 2.5 });
            let tinted = lerp_color(WITHERED_WAX, edge_col, end_vit);
            frame.stroke(
                &arc,
                Stroke {
                    style: canvas::Style::Solid(Color { a: alpha, ..tinted }),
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
                    style: canvas::Style::Solid(Color { a: 0.82, ..*edge_col }),
                    width: if self.compact { 2.0 } else { 2.7 },
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                },
            );
        }

        // Also incorporate explicit live wake_bursts & re-blooms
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
        if self.replay_cursor.is_some() {
            for (vis_i, &orig_i) in visible_indices.iter().enumerate() {
                let rb = lifecycles[orig_i].rebloom_t;
                if rb > 0.01 {
                    node_wake_progress[vis_i] = node_wake_progress[vis_i].max(rb);
                }
            }
        }

        // Determine whether the Boss / Coordinator in central HIVE is currently sleeping
        let boss_sleeping = if self.replay_cursor.is_some() {
            let center_flight = active_flights
                .iter()
                .any(|(_, f, t, _, _)| f.is_none() || t.is_none());
            !center_flight && active_flights.is_empty()
        } else if let Some(ci) = coord_idx {
            all_members[ci].state != "working"
        } else {
            !all_members.is_empty() && !all_members.iter().any(|m| m.state == "working")
        };

        // 4. Central Hive Hub: double-ringed living hex + slowly rotating golden honey arc ring
        let pulse = 0.5 + 0.5 * (self.phase * if boss_sleeping { 1.1 } else { 2.2 }).sin();
        let halo_hex = hex_path(center, hub_r + 6.0 + pulse * if boss_sleeping { 2.5 } else { 5.0 });
        frame.fill(
            &halo_hex,
            Color {
                a: if boss_sleeping { 0.05 + 0.04 * pulse } else { 0.09 + 0.09 * pulse },
                ..honey_gold
            },
        );

        // Slowly rotating 6-segment golden orbital ring around the HIVE core
        let ring_r = hub_r + 5.5;
        let rot_base = self.phase * if boss_sleeping { 0.10 } else { 0.35 };
        for seg in 0..6 {
            let a0 = rot_base + (seg as f32) * (TAU / 6.0);
            let a1 = a0 + 0.55;
            let arc_seg = Path::new(|b| {
                for step in 0..=6 {
                    let a = a0 + (a1 - a0) * (step as f32 / 6.0);
                    let pt = Point::new(center.x + ring_r * a.cos(), center.y + ring_r * a.sin());
                    if step == 0 {
                        b.move_to(pt);
                    } else {
                        b.line_to(pt);
                    }
                }
            });
            frame.stroke(
                &arc_seg,
                Stroke {
                    style: canvas::Style::Solid(Color {
                        a: if boss_sleeping { 0.22 + 0.10 * pulse } else { 0.42 + 0.20 * pulse },
                        ..honey_gold
                    }),
                    width: 1.4,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                },
            );
        }

        let hub_hex = hex_path(center, hub_r);
        frame.fill(&hub_hex, self.bg);
        frame.fill(
            &hub_hex,
            Color {
                a: if boss_sleeping { 0.10 } else { honey_glow.a },
                ..honey_gold
            },
        );
        frame.stroke(
            &hub_hex,
            Stroke {
                style: canvas::Style::Solid(Color {
                    a: if boss_sleeping { 0.68 } else { 1.0 },
                    ..honey_gold
                }),
                width: 2.1,
                line_join: LineJoin::Round,
                ..Stroke::default()
            },
        );
        let inner_hub = hex_path(center, hub_r * 0.78);
        frame.stroke(
            &inner_hub,
            Stroke {
                style: canvas::Style::Solid(Color { a: 0.32, ..honey_gold }),
                width: 0.9,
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
            position: Point::new(center.x, center.y + if self.compact { 7.0 } else { 9.5 }),
            color: Color {
                a: if boss_sleeping { 0.72 } else { 1.0 },
                ..honey_gold
            },
            size: iced::Pixels(if self.compact { 8.0 } else { 9.0 }),
            font: font_semibold(),
            align_x: Horizontal::Center.into(),
            align_y: Vertical::Center,
            ..canvas::Text::default()
        });
        // Show Boss @name pill cleanly right below the central HIVE hex when a member commands HIVE
        if let Some(ci) = coord_idx {
            let bname = truncate_label(&all_members[ci].name, if self.compact { 10 } else { 14 });
            let blabel = format!("@{bname}");
            let bpos = Point::new(center.x, center.y + hub_r + 11.0);
            let bpill_w = (blabel.chars().count() as f32 * 5.2 + 10.0).clamp(40.0, 108.0);
            frame.fill_rectangle(
                Point::new(bpos.x - bpill_w * 0.5, bpos.y - 6.5),
                Size::new(bpill_w, 13.0),
                Color { a: 0.84, ..self.bg },
            );
            frame.fill_text(canvas::Text {
                content: blabel,
                position: bpos,
                color: honey_gold,
                size: iced::Pixels(8.5),
                font: font_semibold(),
                align_x: Horizontal::Center.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });
        }

        // 5. Agent Hexagon Nodes + Organic Withering + Birth Bloom + Wake/Arrival Bursts
        for (i, &orig_i) in visible_indices.iter().enumerate() {
            let m = &all_members[orig_i];
            let lc = lifecycles[orig_i];
            let pt = node_pts[i];
            let outer = is_outer_ring[i];
            let raw_pcol = profile_color(&m.profile);
            // Desaturate color smoothly toward weathered aged wax as vitality drops
            let pcol = lerp_color(WITHERED_WAX, raw_pcol, lc.vitality.powf(0.75));
            let scol = state_color(&m.state, self.accent, self.success, self.danger, self.text_muted);
            let is_awake = if self.replay_cursor.is_some() {
                replay_awake[i]
            } else {
                m.state == "working"
            };
            let is_failed = m.state == "failed" || m.state == "error";
            let vis_alpha = (0.42 + 0.58 * lc.vitality) * lc.birth_t.clamp(0.0, 1.0);

            if outer {
                // Compact mini-hex for outer-ring / withered agents (zero label/Zzz clutter)
                let mini_r = 6.5 * (0.65 + 0.35 * lc.vitality);
                let hex = hex_path(pt, mini_r);
                frame.fill(&hex, Color { a: vis_alpha, ..self.bg });
                frame.fill(
                    &hex,
                    Color {
                        a: (if is_awake { 0.35 } else { 0.14 }) * vis_alpha,
                        ..pcol
                    },
                );
                frame.stroke(
                    &hex,
                    Stroke {
                        style: canvas::Style::Solid(Color {
                            a: vis_alpha,
                            ..if is_failed { self.danger } else { pcol }
                        }),
                        width: if is_awake { 1.6 } else { 1.0 },
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    },
                );
                if lc.vitality > 0.25 {
                    let dot_c = Color {
                        a: vis_alpha,
                        ..if is_awake { self.success } else { scol }
                    };
                    frame.fill(&Path::circle(pt, 2.2), dot_c);
                }
                continue;
            }

            // Effective cell radius shrinks organically with withering & pops in with birth_t
            let eff_r = node_r * (0.64 + 0.36 * lc.vitality) * (0.45 + 0.55 * lc.birth_t);

            // Golden spawn beam from central HIVE + birth-sprout ring when Boss spawns a new agent
            if lc.birth_t < 0.99 {
                let beam = Path::line(center, pt);
                frame.stroke(
                    &beam,
                    Stroke {
                        style: canvas::Style::Solid(Color {
                            a: (1.0 - lc.birth_t) * 0.78,
                            ..honey_gold
                        }),
                        width: 2.2 * (1.0 - lc.birth_t * 0.4),
                        line_cap: LineCap::Round,
                        ..Stroke::default()
                    },
                );
                let sprout_r = eff_r + 3.0 + lc.birth_t * 18.0;
                frame.stroke(
                    &Path::circle(pt, sprout_r),
                    Stroke {
                        style: canvas::Style::Solid(Color {
                            a: (1.0 - lc.birth_t) * 0.85,
                            ..honey_gold
                        }),
                        width: 2.0,
                        ..Stroke::default()
                    },
                );
            }

            // Sender departure flash ring
            if departure_flash[i] > 0.01 {
                let df = departure_flash[i];
                frame.stroke(
                    &hex_path(pt, eff_r + 4.0 + (1.0 - df) * 10.0),
                    Stroke {
                        style: canvas::Style::Solid(Color { a: df * 0.72, ..pcol }),
                        width: 1.8,
                        ..Stroke::default()
                    },
                );
            }

            // Expanding golden wake/arrival ripple + 6 radial pollen sparks!
            let wp = node_wake_progress[i];
            if wp > 0.01 {
                let ring_r = eff_r + 4.0 + wp * 20.0;
                frame.stroke(
                    &Path::circle(pt, ring_r),
                    Stroke {
                        style: canvas::Style::Solid(Color { a: (1.0 - wp) * 0.85, ..honey_gold }),
                        width: 2.2 * (1.0 - wp * 0.5),
                        ..Stroke::default()
                    },
                );
                if lc.rebloom_t > 0.01 {
                    let ring_r2 = eff_r + 2.0 + wp * 12.0;
                    frame.stroke(
                        &Path::circle(pt, ring_r2),
                        Stroke {
                            style: canvas::Style::Solid(Color {
                                a: (1.0 - wp) * 0.65,
                                ..self.success
                            }),
                            width: 1.4,
                            ..Stroke::default()
                        },
                    );
                }
                // 6 tiny radial golden pollen sparks
                let spark_r = eff_r + 3.0 + wp * 16.0;
                let spark_a = (1.0 - wp) * 0.9;
                for s in 0..6 {
                    let ang = (s as f32) * (TAU / 6.0) + orig_i as f32 * 0.4;
                    let sp = Point::new(pt.x + spark_r * ang.cos(), pt.y + spark_r * ang.sin());
                    frame.fill(&Path::circle(sp, 1.8 * (1.0 - wp * 0.4)), Color { a: spark_a, ..honey_gold });
                }
            }

            if is_awake {
                let node_pulse = 0.5 + 0.5 * (self.phase * 3.6 + i as f32 * 1.1).sin();
                let aura = hex_path(pt, eff_r + 4.0 + node_pulse * 4.5);
                frame.fill(&aura, Color { a: 0.14 + 0.12 * node_pulse, ..self.success });
            }

            let hex = hex_path(pt, eff_r);
            frame.fill(&hex, Color { a: (0.45 + 0.55 * lc.vitality) * lc.birth_t, ..self.bg });
            frame.fill(
                &hex,
                Color {
                    a: (if is_awake { 0.18 } else { 0.08 }) * vis_alpha,
                    ..pcol
                },
            );
            frame.stroke(
                &hex,
                Stroke {
                    style: canvas::Style::Solid(Color {
                        a: vis_alpha,
                        ..if is_failed { self.danger } else { pcol }
                    }),
                    width: if is_awake { 2.2 } else { 1.1 + 0.5 * lc.vitality },
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                },
            );

            // Organic hairline wax cracks when cell is withering (vitality < 0.58)
            if lc.vitality < 0.58 {
                let crack_strength = ((0.58 - lc.vitality) / 0.48).clamp(0.0, 1.0);
                let crack_col = Color::from_rgba8(0x28, 0x22, 0x1A, 0.55 * crack_strength * lc.birth_t);
                for c_idx in 0..3 {
                    let base_a = (orig_i as f32 * 1.7 + c_idx as f32 * 2.09) % TAU;
                    let mid_r = eff_r * (0.35 + 0.18 * crack_strength);
                    let end_r = eff_r * (0.72 + 0.22 * crack_strength);
                    let p_start = Point::new(pt.x + base_a.cos() * 2.0, pt.y + base_a.sin() * 2.0);
                    let p_mid = Point::new(
                        pt.x + (base_a + 0.22).cos() * mid_r,
                        pt.y + (base_a + 0.22).sin() * mid_r,
                    );
                    let p_end = Point::new(pt.x + base_a.cos() * end_r, pt.y + base_a.sin() * end_r);
                    let crack = Path::new(|b| {
                        b.move_to(p_start);
                        b.line_to(p_mid);
                        b.line_to(p_end);
                    });
                    frame.stroke(
                        &crack,
                        Stroke {
                            style: canvas::Style::Solid(crack_col),
                            width: 1.0,
                            line_cap: LineCap::Round,
                            ..Stroke::default()
                        },
                    );
                }
            }

            // Status indicator dot on top-right vertex (fades as cell withers)
            if lc.vitality > 0.28 {
                let dot_pt = Point::new(pt.x + eff_r * 0.68, pt.y - eff_r * 0.58);
                let dot_c = Color {
                    a: vis_alpha,
                    ..if is_awake { self.success } else { scol }
                };
                frame.fill(&Path::circle(dot_pt, 3.6), dot_c);
                frame.stroke(
                    &Path::circle(dot_pt, 3.6),
                    Stroke {
                        style: canvas::Style::Solid(self.bg),
                        width: 1.2,
                        ..Stroke::default()
                    },
                );
            }

            // Profile badge inside hex (fixed constant font size!)
            let prof_short = if m.profile.is_empty() || m.profile == "default" {
                "1".to_string()
            } else {
                m.profile.clone()
            };
            frame.fill_text(canvas::Text {
                content: format!("#{prof_short}"),
                position: pt,
                color: Color { a: vis_alpha, ..pcol },
                size: iced::Pixels(if self.compact { 9.5 } else { 10.5 }),
                font: font_semibold(),
                align_x: Horizontal::Center.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });

            // Agent @name label with dark backing pill so text never clashes with honeycomb lines
            let short_name = truncate_label(&m.name, if self.compact || dense { 9 } else { 13 });
            let label_str = format!("@{short_name}");
            let label_pos = Point::new(pt.x, pt.y + eff_r + 10.0);
            let pill_w = (label_str.chars().count() as f32 * 5.4 + 8.0).clamp(32.0, 96.0);
            let pill_h = 13.0_f32;
            frame.fill_rectangle(
                Point::new(label_pos.x - pill_w * 0.5, label_pos.y - pill_h * 0.5),
                Size::new(pill_w, pill_h),
                Color { a: 0.78 * vis_alpha, ..self.bg },
            );
            frame.fill_text(canvas::Text {
                content: label_str,
                position: label_pos,
                color: Color { a: vis_alpha, ..self.text_primary },
                size: iced::Pixels(if self.compact || dense { 8.5 } else { 10.0 }),
                font: font_medium(),
                align_x: Horizontal::Center.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });

            // Agent's own bee: awake & foraging if working, perched sleeping if resting,
            // and gone once the cell has deeply withered (`vitality < 0.35`)
            let bee_scale = if self.compact || dense { 0.72 } else { 0.88 };
            if is_awake {
                let a = self.phase * 1.9 + i as f32 * 2.1;
                let bx = pt.x + (eff_r + 9.0) * a.cos();
                let by = pt.y + (eff_r + 6.5) * (a * 2.0).sin() * 0.65;
                let dx = -(eff_r + 9.0) * a.sin();
                let dy = (eff_r + 6.5) * 2.0 * (a * 2.0).cos() * 0.65;
                draw_bee(
                    &mut frame,
                    Point::new(bx, by),
                    dy.atan2(dx),
                    self.phase * 1.2 + i as f32,
                    bee_scale,
                    false,
                    false,
                );
            } else if lc.vitality >= 0.35 {
                let sleep_pt = Point::new(pt.x - eff_r * 0.72, pt.y - eff_r * 0.68);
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
                        a: ((1.0 - drift) * lc.vitality).clamp(0.12, 0.80),
                        ..self.text_muted
                    };
                    frame.fill_text(canvas::Text {
                        content: if drift < 0.5 { "z".into() } else { "Zzz".into() },
                        position: Point::new(
                            sleep_pt.x + 8.0 + drift * 5.0,
                            sleep_pt.y - 7.0 - drift * 9.0,
                        ),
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

        if !self.compact && (focused || self.replay_cursor.is_some()) {
            let status_txt = if self.replay_cursor.is_some() {
                format!("Born {born_count}/{total_n} · Visible {n}")
            } else {
                format!("Focus {n}/{total_n} active")
            };
            frame.fill_text(canvas::Text {
                content: status_txt,
                position: Point::new(8.0, h - 10.0),
                color: self.text_muted,
                size: iced::Pixels(8.5),
                font: font_medium(),
                align_x: Horizontal::Left.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });
        }

        // 6. One-shot Carrier Bees ONLY for currently in-flight messages (cubic ease-in-out + 5-droplet pollen wake)
        for (idx, vis_from, vis_to, edge_col, raw_t) in active_flights {
            let p0 = vis_from.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            let p2 = vis_to.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
            let ctrl = bezier_control_point(p0, p2, idx);
            let t = ease_in_out_cubic(raw_t);

            for step in 1..=5 {
                let tb = ease_in_out_cubic((raw_t - step as f32 * 0.042).clamp(0.0, 1.0));
                let bp = quad_bezier(p0, ctrl, p2, tb);
                let flutter = (self.phase * 9.0 + step as f32 * 1.4).sin() * 1.3;
                let alpha = (0.62 - step as f32 * 0.10).max(0.08);
                let r = (3.1 - step as f32 * 0.45).max(0.9);
                let droplet_col = lerp_color(honey_gold, edge_col, 0.35);
                frame.fill(
                    &Path::circle(Point::new(bp.x, bp.y + flutter), r),
                    Color { a: alpha, ..droplet_col },
                );
            }

            let pos = quad_bezier(p0, ctrl, p2, t);
            let dir = quad_bezier_tangent(p0, ctrl, p2, t);
            let heading = dir.y.atan2(dir.x);
            let scale = if self.compact { 0.85 } else { 1.12 };
            draw_bee(&mut frame, pos, heading, self.phase + idx as f32 * 1.7, scale, false, false);
        }

        // 7. Boss Bee in Central HIVE: active patrol when working, or curled sleeping with Zzz when resting!
        let boss_scale = if self.compact { 1.18 } else { 1.48 };
        if boss_sleeping {
            let breathe = (self.phase * 1.45).sin() * 1.6;
            let bx = center.x - 1.5;
            let by = center.y - hub_r * 0.28 + breathe;
            draw_bee(
                &mut frame,
                Point::new(bx, by),
                -0.14,
                self.phase * 0.7,
                boss_scale,
                true,
                true,
            );
            let drift = (self.phase * 0.62) % 1.0;
            let z_col = Color {
                a: (1.0 - drift).clamp(0.18, 0.90),
                ..Color::from_rgb8(0xB8, 0xD4, 0xFF)
            };
            frame.fill_text(canvas::Text {
                content: if drift < 0.45 { "z".into() } else { "Zzz".into() },
                position: Point::new(center.x + 14.0 + drift * 7.0, by - 11.0 - drift * 11.0),
                color: z_col,
                size: iced::Pixels(9.5),
                font: font_semibold(),
                align_x: Horizontal::Left.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });
        } else {
            let qt = self.phase * 1.05;
            let qx = center.x + qt.sin() * 7.5;
            let qy = center.y - hub_r * 0.34 + (qt * 2.0).sin() * 3.0;
            let qdx = qt.cos() * 7.5;
            let qdy = (qt * 2.0).cos() * 6.0;
            let q_heading = (qdy.atan2(qdx) * 0.22).clamp(-0.35, 0.35);
            draw_bee(
                &mut frame,
                Point::new(qx, qy),
                q_heading,
                self.phase * 0.95,
                boss_scale,
                true,
                false,
            );
        }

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

        // Boss Coordinator design: crisp high-contrast Officer's Peaked Cap («фуражка») + lit Cigar («сига»)
        if is_queen {
            let cx = head_pt.x - 0.5 * scale;
            let cy = -2.1 * scale;

            // 1. Bold flared officer's cap crown (deep navy with crisp light steel-blue rim so it pops!)
            let cap_top = Path::new(|b| {
                b.move_to(Point::new(cx - 4.2 * scale, cy - 0.4 * scale));
                b.line_to(Point::new(cx - 5.6 * scale, cy - 4.8 * scale));
                b.line_to(Point::new(cx + 4.1 * scale, cy - 5.5 * scale));
                b.line_to(Point::new(cx + 3.2 * scale, cy - 0.7 * scale));
                b.close();
            });
            frame.fill(&cap_top, Color::from_rgb8(0x1E, 0x35, 0x57));
            frame.stroke(
                &cap_top,
                Stroke {
                    style: canvas::Style::Solid(Color::from_rgb8(0x88, 0xB4, 0xE6)),
                    width: 0.95 * scale,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                },
            );

            // 2. Thick bright gold hatband + gleaming gold cockade emblem
            let band = Path::new(|b| {
                b.move_to(Point::new(cx - 4.1 * scale, cy - 0.7 * scale));
                b.line_to(Point::new(cx + 3.3 * scale, cy - 0.9 * scale));
            });
            frame.stroke(
                &band,
                Stroke {
                    style: canvas::Style::Solid(Color::from_rgb8(0xFF, 0xCF, 0x40)),
                    width: 1.75 * scale,
                    line_cap: LineCap::Butt,
                    ..Stroke::default()
                },
            );
            frame.fill(
                &Path::circle(Point::new(cx + 0.6 * scale, cy - 3.0 * scale), 1.45 * scale),
                Color::from_rgb8(0xFF, 0xEE, 0x7A),
            );
            frame.fill(
                &Path::circle(Point::new(cx + 0.6 * scale, cy - 3.0 * scale), 0.55 * scale),
                Color::from_rgb8(0xB8, 0x5D, 0x10),
            );

            // 3. Glossy black visor jutting forward with bright top specular highlight
            let visor = Path::new(|b| {
                b.move_to(Point::new(cx + 0.8 * scale, cy - 0.4 * scale));
                b.line_to(Point::new(cx + 6.9 * scale, cy + 0.5 * scale));
                b.line_to(Point::new(cx + 5.5 * scale, cy + 1.6 * scale));
                b.line_to(Point::new(cx + 0.4 * scale, cy + 0.6 * scale));
                b.close();
            });
            frame.fill(&visor, Color::from_rgb8(0x0B, 0x0E, 0x15));
            let visor_rim = Path::line(
                Point::new(cx + 1.2 * scale, cy - 0.15 * scale),
                Point::new(cx + 6.4 * scale, cy + 0.6 * scale),
            );
            frame.stroke(
                &visor_rim,
                Stroke {
                    style: canvas::Style::Solid(Color::from_rgba8(0xC8, 0xDE, 0xF8, 0.55)),
                    width: 0.65 * scale,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                },
            );

            // 4. Bold lit cigar («сига») with dark outline, ash collar, fiery pulsing ember & rising smoke
            let cig_start = Point::new(head_pt.x + 1.1 * scale, 1.3 * scale);
            let cig_tip = Point::new(head_pt.x + 7.6 * scale, 2.9 * scale);
            let cigar = Path::line(cig_start, cig_tip);
            frame.stroke(
                &cigar,
                Stroke {
                    style: canvas::Style::Solid(Color::from_rgb8(0x1C, 0x10, 0x07)),
                    width: 3.1 * scale,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                },
            );
            frame.stroke(
                &cigar,
                Stroke {
                    style: canvas::Style::Solid(Color::from_rgb8(0xA8, 0x64, 0x2C)),
                    width: 2.25 * scale,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                },
            );
            let ember_pulse = 0.5 + 0.5 * (anim_t * if sleeping { 2.2 } else { 5.4 }).sin();
            frame.fill(&Path::circle(cig_tip, 1.45 * scale), Color::from_rgb8(0xCB, 0xD5, 0xE1));
            let ember_pt = Point::new(cig_tip.x + 0.7 * scale, cig_tip.y + 0.15 * scale);
            frame.fill(
                &Path::circle(ember_pt, (1.35 + 0.40 * ember_pulse) * scale),
                Color::from_rgba8(0xFF, 0x4D, 0x1A, if sleeping { 0.65 + 0.15 * ember_pulse } else { 0.90 + 0.10 * ember_pulse }),
            );
            frame.fill(
                &Path::circle(ember_pt, 3.0 * scale),
                Color::from_rgba8(0xFF, 0x92, 0x24, if sleeping { 0.18 + 0.10 * ember_pulse } else { 0.34 + 0.18 * ember_pulse }),
            );

            // 3 animated curling smoke puffs drifting upward from the cigar tip
            let smoke_speed = if sleeping { 0.38 } else { 0.68 };
            for puff in 0..3 {
                let t = (anim_t * smoke_speed + puff as f32 * 0.33) % 1.0;
                let sx = cig_tip.x + (1.5 + t * 4.5 + (t * 6.0 + puff as f32).sin() * 1.6) * scale;
                let sy = cig_tip.y - (2.6 + t * 11.5) * scale;
                let sr = (1.35 + t * 2.5) * scale;
                let sa = (1.0 - t) * if sleeping { 0.38 } else { 0.58 };
                frame.fill(&Path::circle(Point::new(sx, sy), sr), Color::from_rgba8(0xE2, 0xEC, 0xF8, sa));
            }
        }
    });
}

fn draw_honeycomb_grid(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    center: Point,
    phase: f32,
    border: Color,
) {
    let r = 18.0_f32;
    let dx = r * 1.5;
    let dy = r * 3.0_f32.sqrt();
    let cols = (w / dx) as i32 + 2;
    let rows = (h / dy) as i32 + 2;
    let base_r = border.r * 0.45 + 0.96 * 0.55;
    let base_g = border.g * 0.45 + 0.72 * 0.55;
    let base_b = border.b * 0.45 + 0.18 * 0.55;

    for col in 0..cols {
        for row in 0..rows {
            let cx = col as f32 * dx;
            let cy = row as f32 * dy + if col % 2 == 1 { dy * 0.5 } else { 0.0 };
            let dist = (cx - center.x).hypot(cy - center.y);
            let wave = 0.5 + 0.5 * (dist * 0.022 - phase * 1.35).sin();
            let alpha = 0.045 + 0.055 * wave;
            let stroke_col = Color {
                r: base_r,
                g: base_g,
                b: base_b,
                a: alpha,
            };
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

        let lifecycles = compute_member_lifecycles(self.snap, self.replay_cursor);
        let label_w = 88.0_f32;
        let pad_r = 16.0_f32;
        let pad_t = 18.0_f32;
        let track_w = (w - label_w - pad_r).max(40.0);
        let max_rows = ((h - pad_t - 8.0) / 21.0).floor().max(1.0) as usize;

        let mut row_indices: Vec<usize> = (0..members.len())
            .filter(|&i| self.replay_cursor.is_none() || lifecycles[i].is_born)
            .collect();
        row_indices.sort_by(|&a, &b| {
            let wa = usize::from(self.replay_cursor.is_none() && members[a].state == "working");
            let wb = usize::from(self.replay_cursor.is_none() && members[b].state == "working");
            wb.cmp(&wa)
                .then_with(|| lifecycles[b].vitality.total_cmp(&lifecycles[a].vitality))
                .then_with(|| lifecycles[b].last_seen_seq.cmp(&lifecycles[a].last_seen_seq))
                .then_with(|| members[b].wake_count.cmp(&members[a].wake_count))
                .then_with(|| members[a].name.cmp(&members[b].name))
        });
        row_indices.truncate(max_rows);
        let row_h = ((h - pad_t - 8.0) / row_indices.len().max(1) as f32).clamp(20.0, 30.0);

        let max_seq = self
            .snap
            .head_seq
            .max(self.snap.messages.last().map(|m| m.seq).unwrap_or(1))
            .max(1) as f32;

        // Vertical grid ticks (#1, 25%, 50%, 75%, #head for wider canvases)
        let tick_fracs: &[f32] = if track_w >= 260.0 {
            &[0.0, 0.25, 0.5, 0.75, 1.0]
        } else {
            &[0.0, 0.5, 1.0]
        };
        for &frac in tick_fracs {
            let seq_num = if frac <= 0.001 {
                1usize
            } else {
                ((max_seq * frac).round() as usize).max(1)
            };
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
                content: format!("#{seq_num}"),
                position: Point::new(x, 8.0),
                color: self.text_muted,
                size: iced::Pixels(9.0),
                align_x: Horizontal::Center.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });
        }

        let honey_gold = Color::from_rgb8(0xF5, 0xB8, 0x2E);
        let clip_seq = self.replay_cursor.map(|c| c + 0.1).unwrap_or(max_seq + 1.0);

        for (row_i, &orig_i) in row_indices.iter().enumerate() {
            let m = &members[orig_i];
            let lc = lifecycles[orig_i];
            let cy = pad_t + row_i as f32 * row_h + row_h * 0.5;
            let raw_pcol = profile_color(&m.profile);
            let pcol = lerp_color(WITHERED_WAX, raw_pcol, lc.vitality.powf(0.75));
            let scol = state_color(&m.state, self.accent, self.success, self.danger, self.text_muted);
            let row_alpha = 0.38 + 0.62 * lc.vitality;

            // Profile color dot + @name
            frame.fill(&Path::circle(Point::new(10.0, cy), 3.4), Color { a: row_alpha, ..pcol });
            frame.fill_text(canvas::Text {
                content: format!("@{}", truncate_label(&m.name, 9)),
                position: Point::new(18.0, cy),
                color: Color { a: row_alpha, ..self.text_primary },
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
                    style: canvas::Style::Solid(Color { a: 0.25 * row_alpha, ..self.border }),
                    width: 2.0,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                },
            );

            // Active span bar from first message/mention to last visible activity
            if let (Some(s0), Some(s1)) = (lc.first_seen_seq, lc.last_seen_seq) {
                let x0 = label_w + ((s0.saturating_sub(1) as f32) / max_seq).clamp(0.0, 1.0) * track_w;
                let x1 = if m.state == "working" && self.replay_cursor.is_none() {
                    label_w + track_w
                } else {
                    label_w + ((s1 as f32) / max_seq).clamp(0.0, 1.0) * track_w
                };
                let bar_w = (x1 - x0).max(5.0);
                frame.fill_rectangle(
                    Point::new(x0, cy - 3.5),
                    Size::new(bar_w, 7.0),
                    Color { a: 0.36 * row_alpha, ..pcol },
                );
            }

            // Plot message circles and mention/wake diamonds (clipped to replay_cursor)
            let lname = m.name.to_lowercase();
            for msg in &self.snap.messages {
                if (msg.seq as f32) > clip_seq {
                    break;
                }
                let x = label_w + ((msg.seq as f32) / max_seq).clamp(0.0, 1.0) * track_w;
                if msg.author.to_lowercase() == lname {
                    frame.fill(&Path::circle(Point::new(x, cy), 3.8), Color { a: row_alpha, ..pcol });
                } else if msg.mentions.iter().any(|t| t.to_lowercase() == lname) {
                    let diamond = Path::new(|b| {
                        let r = 3.5;
                        b.move_to(Point::new(x, cy - r));
                        b.line_to(Point::new(x + r, cy));
                        b.line_to(Point::new(x, cy + r));
                        b.line_to(Point::new(x - r, cy));
                        b.close();
                    });
                    frame.fill(&diamond, Color { a: row_alpha, ..honey_gold });
                }
            }

            // Pulsing live tip if working
            if m.state == "working" && self.replay_cursor.is_none() {
                let pulse = 0.5 + 0.5 * (self.phase * 4.0 + row_i as f32).sin();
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
                style: canvas::Style::Solid(Color { a: 0.82, ..honey_gold }),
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

/// Compact animated bee badge (`42x28`) for Roster cards in the Overview tab:
/// - `working`: actively hovering/bobbing bee with fast-flapping wings + emerald pollen glow
/// - `sleeping` (`!working && vitality >= 0.35 && !failed`): curled perched bee + floating `z`/`Zzz`
/// - `withered` (`vitality < 0.35 || failed`): desaturated cracked aged-wax mini-hex + dim dormant bee
pub struct RosterBeeCanvas {
    pub phase: f32,
    pub is_boss: bool,
    pub is_working: bool,
    pub is_failed: bool,
    pub vitality: f32,
    pub profile_col: Color,
    pub success: Color,
    pub danger: Color,
    pub text_muted: Color,
    pub seed: f32,
}

impl<Message> canvas::Program<Message> for RosterBeeCanvas {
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
        let cx = bounds.width * 0.42;
        let cy = bounds.height * 0.58;
        let withered = !self.is_working && (self.vitality < 0.35 || self.is_failed);
        let accent_col = if self.is_boss {
            Color::from_rgb8(0xF5, 0xB8, 0x2E)
        } else if self.is_failed {
            self.danger
        } else {
            lerp_color(WITHERED_WAX, self.profile_col, self.vitality.powf(0.75))
        };

        // Mini honeycomb cell backdrop behind the bee
        let cell_r = if withered && !self.is_boss { 9.5 } else { 11.5 };
        let cell_hex = hex_path(Point::new(cx, cy), cell_r);
        let cell_alpha = if withered { 0.48 } else { 0.90 };
        frame.fill(
            &cell_hex,
            Color {
                a: if self.is_working { 0.24 } else if self.is_boss { 0.15 } else { 0.11 },
                ..accent_col
            },
        );
        frame.stroke(
            &cell_hex,
            Stroke {
                style: canvas::Style::Solid(Color { a: cell_alpha, ..accent_col }),
                width: if self.is_boss || self.is_working { 1.7 } else { 1.1 },
                line_join: LineJoin::Round,
                ..Stroke::default()
            },
        );

        if self.is_working {
            // Energetic hovering figure-8 bobbing + working shimmer + fast-flapping wings
            let t = self.phase * (if self.is_boss { 1.6 } else { 2.8 }) + self.seed * 1.9;
            let pulse = 0.5 + 0.5 * (t * 1.6).sin();
            frame.fill(
                &Path::circle(Point::new(cx, cy), cell_r + 2.0 + pulse * 2.5),
                Color { a: 0.12 + 0.10 * pulse, ..if self.is_boss { accent_col } else { self.success } },
            );
            let bx = cx + t.cos() * (if self.is_boss { 2.0 } else { 3.8 });
            let by = cy - 0.5 + (t * 2.0).sin() * (if self.is_boss { 1.2 } else { 2.4 });
            let heading = if self.is_boss {
                (t.sin() * -0.14).clamp(-0.2, 0.2)
            } else {
                ((t * 2.0).cos() * 4.8).atan2(-t.sin() * 3.8) * 0.25
            };
            draw_bee(
                &mut frame,
                Point::new(bx, by),
                heading,
                self.phase * 1.3 + self.seed,
                if self.is_boss { 1.06 } else { 0.92 },
                self.is_boss,
                false,
            );
        } else if withered {
            // Withered cracked wax cell + dormant bee (Boss still keeps cap & cigar!)
            let crack = Path::new(|b| {
                b.move_to(Point::new(cx - 5.0, cy - 4.0));
                b.line_to(Point::new(cx, cy));
                b.line_to(Point::new(cx + 5.5, cy + 3.5));
            });
            frame.stroke(
                &crack,
                Stroke {
                    style: canvas::Style::Solid(Color::from_rgba8(0x28, 0x22, 0x1A, 0.65)),
                    width: 1.0,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                },
            );
            draw_bee(
                &mut frame,
                Point::new(cx, cy + 1.0),
                0.15,
                self.phase * 0.5 + self.seed,
                if self.is_boss { 0.88 } else { 0.66 },
                self.is_boss,
                true,
            );
        } else {
            // Sleeping perched bee + animated floating z / Zzz (Boss can sleep too, keeping cap & cigar!)
            let breathe = (self.phase * 1.6 + self.seed).sin() * 0.7;
            draw_bee(
                &mut frame,
                Point::new(cx - 1.0, cy + 1.0 + breathe),
                -0.16,
                self.phase + self.seed,
                if self.is_boss { 1.00 } else { 0.86 },
                self.is_boss,
                true,
            );
            let drift = (self.phase * 0.7 + self.seed * 0.37) % 1.0;
            let z_col = Color {
                a: (1.0 - drift).clamp(0.18, 0.88),
                ..if self.is_boss { Color::from_rgb8(0xB8, 0xD4, 0xFF) } else { self.text_muted }
            };
            frame.fill_text(canvas::Text {
                content: if drift < 0.48 { "z".into() } else { "Zzz".into() },
                position: Point::new(cx + 8.0 + drift * 4.0, cy - 4.0 - drift * 7.5),
                color: z_col,
                size: iced::Pixels(8.5),
                font: font_medium(),
                align_x: Horizontal::Left.into(),
                align_y: Vertical::Center,
                ..canvas::Text::default()
            });
        }

        vec![frame.into_geometry()]
    }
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

    #[test]
    fn lifecycle_enforces_chronological_birth_in_replay() {
        let snap = build_demo_snapshot(1.0);
        // At cursor = 0.5: seq 1 has queen-1, coder-3, backend-3; qa-4 is first seen at seq 3, reviewer-2 at seq 4.
        let lc_early = compute_member_lifecycles(&snap, Some(0.5));
        assert!(lc_early[0].is_born, "queen-1 should be born at seq 0.5");
        assert!(lc_early[1].is_born, "coder-3 should be born at seq 0.5");
        assert!(lc_early[2].is_born, "backend-3 should be born at seq 0.5");
        assert!(!lc_early[3].is_born, "qa-4 must NOT be born before seq 3");
        assert!(!lc_early[4].is_born, "reviewer-2 must NOT be born before seq 4");

        // At cursor = 4.0: everyone is born.
        let lc_mid = compute_member_lifecycles(&snap, Some(4.0));
        assert!(lc_mid.iter().all(|l| l.is_born));
    }

    #[test]
    fn lifecycle_withers_inactive_agents_over_long_swarm() {
        let mut snap = build_demo_snapshot(1.0);
        snap.head_seq = 120;
        // Make reviewer-2 last active at seq 5 while queen-1 posts at seq 120.
        snap.messages.push(SwarmBoardMessage {
            seq: 120,
            author: "queen-1".into(),
            profile: "default".into(),
            channel: "main".into(),
            text: "Late milestone".into(),
            mentions: vec!["coder-3".into()],
            ..Default::default()
        });
        snap.members[0].state = "working".into();
        snap.members[4].state = "waiting".into();

        let lc = compute_member_lifecycles(&snap, None);
        assert!(lc[0].vitality > 0.95, "active queen-1 should be vibrant");
        assert!(
            lc[4].vitality < 0.25,
            "reviewer-2 idle for 115 msgs should wither (got {})",
            lc[4].vitality
        );
    }
}
