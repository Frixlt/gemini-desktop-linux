use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ipc_swarm::SwarmSnapshot;
use crate::swarm_viz::{
    MemberLifecycle, SwarmEdge, WITHERED_WAX, compute_member_lifecycles, coordinator_rank,
    ease_in_out_cubic, ease_out_back, extract_edges, find_coordinator_idx, lerp_color,
    profile_color, replay_duration_secs,
};

pub const EXPORT_W: usize = 1920;
pub const EXPORT_H: usize = 1080;
const FPS: usize = 30;

// Broadcast 3-panel 1080p layout constants
const HEADER_H: i32 = 64;
const STAGE_W: i32 = 1280;
const STAGE_H: i32 = 676; // y: 64..740
const TIMELINE_Y: i32 = HEADER_H + STAGE_H; // 740..1080 (340px tall!)
const TIMELINE_LABEL_X: i32 = 24;
const TIMELINE_TRACK_X: i32 = 250;
const TIMELINE_TRACK_W: i32 = 1636; // 250..1886
const SPARKLINE_BINS: usize = 120;

const BG_DARK: [u8; 3] = [14, 16, 21];
const BG_PANEL: [u8; 3] = [20, 23, 30];
const BG_CARD: [u8; 3] = [27, 31, 41];
const BORDER_SUBTLE: [u8; 3] = [52, 58, 74];
const HONEY: [u8; 3] = [245, 184, 46];
const EMERALD: [u8; 3] = [52, 211, 153];
const TEXT_PRIMARY: [u8; 3] = [235, 240, 248];
const TEXT_MUTED: [u8; 3] = [142, 152, 172];

struct Canvas2D {
    w: usize,
    h: usize,
    buf: Vec<u8>,
}

impl Canvas2D {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            buf: vec![0u8; w * h * 3],
        }
    }

    fn from_base(w: usize, h: usize, base: &[u8]) -> Self {
        Self {
            w,
            h,
            buf: base.to_vec(),
        }
    }

    fn copy_from_base(&mut self, base: &[u8]) {
        self.buf.copy_from_slice(base);
    }

    fn clear(&mut self, rgb: [u8; 3]) {
        for px in self.buf.as_chunks_mut::<3>().0 {
            *px = rgb;
        }
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || alpha <= 0.002 {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        let inv = 1.0 - a;
        let idx = (y as usize * self.w + x as usize) * 3;
        self.buf[idx] = (self.buf[idx] as f32 * inv + rgb[0] as f32 * a) as u8;
        self.buf[idx + 1] = (self.buf[idx + 1] as f32 * inv + rgb[1] as f32 * a) as u8;
        self.buf[idx + 2] = (self.buf[idx + 2] as f32 * inv + rgb[2] as f32 * a) as u8;
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, rgb: [u8; 3], alpha: f32) {
        if alpha <= 0.002 || r <= 0.1 {
            return;
        }
        let min_x = (cx - r - 1.0).floor().max(0.0) as i32;
        let max_x = (cx + r + 1.0).ceil().min((self.w - 1) as f32) as i32;
        let min_y = (cy - r - 1.0).floor().max(0.0) as i32;
        let max_y = (cy + r + 1.0).ceil().min((self.h - 1) as f32) as i32;
        for y in min_y..=max_y {
            let dy = y as f32 - cy;
            for x in min_x..=max_x {
                let d = (x as f32 - cx).hypot(dy);
                if d <= r + 0.85 {
                    let cov = (r + 0.85 - d).clamp(0.0, 1.0);
                    self.blend_px(x, y, rgb, alpha * cov);
                }
            }
        }
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, rgb: [u8; 3], alpha: f32) {
        if alpha <= 0.002 || r <= 0.2 {
            return;
        }
        let half = thickness * 0.5;
        let min_x = (cx - r - half - 1.5).floor().max(0.0) as i32;
        let max_x = (cx + r + half + 1.5).ceil().min((self.w - 1) as f32) as i32;
        let min_y = (cy - r - half - 1.5).floor().max(0.0) as i32;
        let max_y = (cy + r + half + 1.5).ceil().min((self.h - 1) as f32) as i32;
        for y in min_y..=max_y {
            let dy = y as f32 - cy;
            for x in min_x..=max_x {
                let d = ((x as f32 - cx).hypot(dy) - r).abs();
                if d <= half + 0.85 {
                    let cov = (half + 0.85 - d).clamp(0.0, 1.0);
                    self.blend_px(x, y, rgb, alpha * cov);
                }
            }
        }
    }

    /// Fast anti-aliased capsule line rasterizer (much faster and cleaner than stamping circles).
    #[allow(clippy::too_many_arguments)]
    fn draw_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, rgb: [u8; 3], alpha: f32) {
        if alpha <= 0.002 {
            return;
        }
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len_sq = dx * dx + dy * dy;
        let half = (width * 0.5).max(0.5);
        if len_sq < 0.25 {
            self.fill_circle(x0, y0, half, rgb, alpha);
            return;
        }
        let pad = half + 1.2;
        let min_x = x0.min(x1).floor().sub_clamped(pad, 0.0) as i32;
        let max_x = (x0.max(x1) + pad).ceil().min((self.w - 1) as f32) as i32;
        let min_y = y0.min(y1).floor().sub_clamped(pad, 0.0) as i32;
        let max_y = (y0.max(y1) + pad).ceil().min((self.h - 1) as f32) as i32;
        let inv_len_sq = 1.0 / len_sq;

        for y in min_y..=max_y {
            let py = y as f32 - y0;
            for x in min_x..=max_x {
                let px = x as f32 - x0;
                let t = ((px * dx + py * dy) * inv_len_sq).clamp(0.0, 1.0);
                let cx = px - dx * t;
                let cy = py - dy * t;
                let d = (cx * cx + cy * cy).sqrt();
                if d <= half + 0.85 {
                    let cov = (half + 0.85 - d).clamp(0.0, 1.0);
                    self.blend_px(x, y, rgb, alpha * cov);
                }
            }
        }
    }

    fn fill_hex(&mut self, cx: f32, cy: f32, r: f32, rgb: [u8; 3], alpha: f32) {
        if alpha <= 0.002 || r <= 0.5 {
            return;
        }
        let verts = hex_verts(cx, cy, r);
        let min_x = (cx - r - 1.0).floor().max(0.0) as i32;
        let max_x = (cx + r + 1.0).ceil().min((self.w - 1) as f32) as i32;
        let min_y = (cy - r - 1.0).floor().max(0.0) as i32;
        let max_y = (cy + r + 1.0).ceil().min((self.h - 1) as f32) as i32;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                if point_in_convex_poly(x as f32, y as f32, &verts) {
                    self.blend_px(x, y, rgb, alpha);
                }
            }
        }
    }

    fn stroke_hex(&mut self, cx: f32, cy: f32, r: f32, width: f32, rgb: [u8; 3], alpha: f32) {
        if alpha <= 0.002 || r <= 0.5 {
            return;
        }
        let verts = hex_verts(cx, cy, r);
        for i in 0..6 {
            let (x0, y0) = verts[i];
            let (x1, y1) = verts[(i + 1) % 6];
            self.draw_line(x0, y0, x1, y1, width, rgb, alpha);
        }
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, rgb: [u8; 3], alpha: f32) {
        if alpha <= 0.002 || w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w as i32);
        let y1 = (y + h).min(self.h as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_px(px, py, rgb, alpha);
            }
        }
    }

    fn fill_diamond(&mut self, cx: f32, cy: f32, r: f32, rgb: [u8; 3], alpha: f32) {
        let min_x = (cx - r - 1.0).floor().max(0.0) as i32;
        let max_x = (cx + r + 1.0).ceil().min((self.w - 1) as f32) as i32;
        let min_y = (cy - r - 1.0).floor().max(0.0) as i32;
        let max_y = (cy + r + 1.0).ceil().min((self.h - 1) as f32) as i32;
        for y in min_y..=max_y {
            let dy = (y as f32 - cy).abs();
            for x in min_x..=max_x {
                let d = (x as f32 - cx).abs() + dy;
                if d <= r + 0.6 {
                    let cov = (r + 0.6 - d).clamp(0.0, 1.0);
                    self.blend_px(x, y, rgb, alpha * cov);
                }
            }
        }
    }

    fn draw_text_left(&mut self, x_start: i32, y_top: i32, text: &str, scale: i32, rgb: [u8; 3], alpha: f32) {
        if alpha <= 0.002 || text.is_empty() {
            return;
        }
        let char_w = 6 * scale;
        let mut x = x_start;
        for ch in text.chars() {
            let glyph = bitmap_glyph(ch);
            for (row_idx, bits) in glyph.iter().enumerate() {
                for col_idx in 0..5 {
                    if (bits >> (4 - col_idx)) & 1 == 1 {
                        self.fill_rect(
                            x + col_idx * scale,
                            y_top + row_idx as i32 * scale,
                            scale,
                            scale,
                            rgb,
                            alpha,
                        );
                    }
                }
            }
            x += char_w;
        }
    }

    fn draw_text_centered(&mut self, cx: f32, cy: f32, text: &str, scale: i32, rgb: [u8; 3], alpha: f32) {
        let char_w = 6 * scale;
        let total_w = text.chars().count() as i32 * char_w;
        let x = cx as i32 - total_w / 2;
        let y = cy as i32 - (7 * scale) / 2;
        self.draw_text_left(x, y, text, scale, rgb, alpha);
    }
}

trait SubClamped {
    fn sub_clamped(self, rhs: f32, floor: f32) -> f32;
}
impl SubClamped for f32 {
    #[inline]
    fn sub_clamped(self, rhs: f32, floor: f32) -> f32 {
        (self - rhs).max(floor)
    }
}

fn hex_verts(cx: f32, cy: f32, r: f32) -> [(f32, f32); 6] {
    let mut out = [(0.0, 0.0); 6];
    for (i, slot) in out.iter_mut().enumerate() {
        let a = PI / 6.0 + (i as f32) * (PI / 3.0);
        *slot = (cx + r * a.cos(), cy + r * a.sin());
    }
    out
}

fn point_in_convex_poly(px: f32, py: f32, verts: &[(f32, f32); 6]) -> bool {
    let mut pos = 0;
    let mut neg = 0;
    for i in 0..6 {
        let (x0, y0) = verts[i];
        let (x1, y1) = verts[(i + 1) % 6];
        let cross = (x1 - x0) * (py - y0) - (y1 - y0) * (px - x0);
        if cross > 0.0 {
            pos += 1;
        } else if cross < 0.0 {
            neg += 1;
        }
        if pos > 0 && neg > 0 {
            return false;
        }
    }
    true
}

fn color_to_rgb(c: iced::Color) -> [u8; 3] {
    [
        (c.r * 255.0).clamp(0.0, 255.0) as u8,
        (c.g * 255.0).clamp(0.0, 255.0) as u8,
        (c.b * 255.0).clamp(0.0, 255.0) as u8,
    ]
}

fn bezier_ctrl(p0: (f32, f32), p2: (f32, f32), seed: usize) -> (f32, f32) {
    let mx = (p0.0 + p2.0) * 0.5;
    let my = (p0.1 + p2.1) * 0.5;
    let dx = p2.0 - p0.0;
    let dy = p2.1 - p0.1;
    let len = dx.hypot(dy).max(1.0);
    let sign = if seed.is_multiple_of(2) { 1.0 } else { -1.0 };
    let bend = (len * 0.22).clamp(28.0, 96.0) * sign;
    (mx - (dy / len) * bend, my + (dx / len) * bend)
}

fn quad_pt(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    (
        u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
        u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1,
    )
}

fn quad_tan(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    (
        2.0 * u * (p1.0 - p0.0) + 2.0 * t * (p2.0 - p1.0),
        2.0 * u * (p1.1 - p0.1) + 2.0 * t * (p2.1 - p1.1),
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_bee_raster(
    cv: &mut Canvas2D,
    cx: f32,
    cy: f32,
    heading: f32,
    anim_t: f32,
    scale: f32,
    sleeping: bool,
    is_queen: bool,
    alpha: f32,
) {
    if alpha <= 0.05 {
        return;
    }
    let (s, c) = heading.sin_cos();
    let rot = |lx: f32, ly: f32| -> (f32, f32) { (cx + lx * c - ly * s, cy + lx * s + ly * c) };

    // Wings
    let flap = if sleeping { 0.12 } else { (anim_t * 24.0).sin() * 0.48 };
    let wing_rgb = [225, 245, 255];
    for sign in [-1.0_f32, 1.0_f32] {
        let wy = sign * (if sleeping { 3.2 } else { 5.4 + flap * 3.0 }) * scale;
        let (wx, wy_r) = rot(-scale, wy);
        cv.fill_circle(
            wx,
            wy_r,
            3.8 * scale,
            wing_rgb,
            (if sleeping { 0.42 } else { 0.74 }) * alpha,
        );
    }

    // Golden body + crisp stripes
    let gold = if sleeping { [217, 168, 58] } else { [248, 196, 47] };
    let dark = [35, 24, 12];
    for ox in [-3.2, 0.0, 3.2] {
        let (bx, by) = rot(ox * scale, 0.0);
        let r = if ox == 0.0 { 4.8 } else { 4.2 } * scale;
        cv.fill_circle(bx, by, r, gold, alpha);
    }
    for sx in [-2.4 * scale, 1.4 * scale] {
        let (p0x, p0y) = rot(sx, -4.0 * scale);
        let (p1x, p1y) = rot(sx, 4.0 * scale);
        cv.draw_line(p0x, p0y, p1x, p1y, 2.2 * scale, dark, 0.95 * alpha);
    }

    // Head
    let (hx, hy) = rot(6.5 * scale, 0.0);
    cv.fill_circle(hx, hy, 2.8 * scale, dark, alpha);

    // Boss Coordinator design: crisp high-contrast Officer's Peaked Cap («фуражка») + lit Cigar («сига»)
    if is_queen {
        // Bold cap crown with crisp steel-blue highlight top edge
        let (r0x, r0y) = rot(1.2 * scale, -7.8 * scale);
        let (r1x, r1y) = rot(9.6 * scale, -8.3 * scale);
        cv.draw_line(r0x, r0y, r1x, r1y, 1.6 * scale, [136, 180, 230], 0.92 * alpha);
        let (c0x, c0y) = rot(1.6 * scale, -5.6 * scale);
        let (c1x, c1y) = rot(9.4 * scale, -6.1 * scale);
        cv.draw_line(c0x, c0y, c1x, c1y, 5.4 * scale, [30, 53, 87], alpha);
        // Thick bright gold hatband + cockade emblem
        let (b0x, b0y) = rot(1.9 * scale, -3.1 * scale);
        let (b1x, b1y) = rot(9.2 * scale, -3.3 * scale);
        cv.draw_line(b0x, b0y, b1x, b1y, 2.2 * scale, [255, 207, 64], alpha);
        let (starx, stary) = rot(6.5 * scale, -5.5 * scale);
        cv.fill_circle(starx, stary, 1.8 * scale, [255, 238, 122], alpha);
        cv.fill_circle(starx, stary, 0.7 * scale, [184, 93, 16], alpha);
        // Glossy black visor with subtle top sheen
        let (v0x, v0y) = rot(7.0 * scale, -2.5 * scale);
        let (v1x, v1y) = rot(13.2 * scale, -1.2 * scale);
        cv.draw_line(v0x, v0y, v1x, v1y, 2.4 * scale, [11, 14, 21], alpha);
        cv.draw_line(v0x, v0y - 0.8 * scale, v1x, v1y - 0.8 * scale, 0.8 * scale, [200, 222, 248], 0.55 * alpha);

        // Bold lit cigar («сига») with dark outline, ash, fiery ember & rising smoke
        let (s0x, s0y) = rot(7.2 * scale, 1.5 * scale);
        let (s1x, s1y) = rot(14.5 * scale, 3.3 * scale);
        cv.draw_line(s0x, s0y, s1x, s1y, 3.6 * scale, [28, 16, 7], alpha);
        cv.draw_line(s0x, s0y, s1x, s1y, 2.6 * scale, [168, 100, 44], alpha);
        cv.fill_circle(s1x, s1y, 1.75 * scale, [203, 213, 225], alpha);
        let pulse = 0.5 + 0.5 * (anim_t * if sleeping { 2.2 } else { 5.4 }).sin();
        cv.fill_circle(s1x + 0.9 * scale, s1y, (1.7 + 0.45 * pulse) * scale, [255, 77, 26], alpha);
        cv.fill_circle(s1x + 0.9 * scale, s1y, 3.8 * scale, [255, 146, 36], (if sleeping { 0.22 } else { 0.36 }) * alpha);
        let smoke_spd = if sleeping { 0.38 } else { 0.68 };
        for puff in 0..3 {
            let pt = (anim_t * smoke_spd + puff as f32 * 0.33) % 1.0;
            let px = s1x + (2.0 + pt * 5.8 + (pt * 6.0 + puff as f32).sin() * 2.2) * scale;
            let py = s1y - (3.4 + pt * 14.0) * scale;
            cv.fill_circle(
                px,
                py,
                (1.8 + pt * 3.1) * scale,
                [226, 236, 248],
                (1.0 - pt) * (if sleeping { 0.40 } else { 0.60 }) * alpha,
            );
        }
    }

    // Sleeping Z bubble
    if sleeping {
        let drift = (anim_t * 1.1) % 1.0;
        cv.draw_text_centered(
            cx + 14.0 * scale,
            cy - (11.0 + drift * 10.0) * scale,
            if drift < 0.5 { "Z" } else { "ZZ" },
            1,
            [180, 210, 255],
            ((1.0 - drift) * alpha).clamp(0.12, 0.85),
        );
    }
}

/// Precomputed immutable data for fast multi-threaded 1080p frame rendering.
struct ExportContext<'a> {
    snap: &'a SwarmSnapshot,
    edges: Vec<SwarmEdge>,
    max_seq: f32,
    spark_bins: [u32; SPARKLINE_BINS],
    spark_max: u32,
    base_buf: Vec<u8>,
}

impl<'a> ExportContext<'a> {
    fn new(snap: &'a SwarmSnapshot) -> Self {
        let edges = extract_edges(snap);
        let max_seq = snap
            .head_seq
            .max(snap.messages.last().map(|m| m.seq).unwrap_or(1))
            .max(1) as f32;

        // Precompute message-density sparkline bins across #1..#max_seq
        let mut spark_bins = [0u32; SPARKLINE_BINS];
        for msg in &snap.messages {
            let frac = ((msg.seq.saturating_sub(1) as f32) / max_seq).clamp(0.0, 0.9999);
            let b = (frac * SPARKLINE_BINS as f32) as usize;
            spark_bins[b] += 1;
        }
        let spark_max = spark_bins.iter().copied().max().unwrap_or(1).max(1);

        // Pre-bake static dark backdrop + high-res honeycomb + panel frames + timeline grid
        let mut base = Canvas2D::new(EXPORT_W, EXPORT_H);
        base.clear(BG_DARK);

        // Main Hive stage background + crisp honeycomb grid
        base.fill_rect(0, HEADER_H, STAGE_W, STAGE_H, [16, 19, 25], 1.0);
        let r_bg = 30.0_f32;
        let dx_bg = r_bg * 1.5;
        let dy_bg = r_bg * 3.0_f32.sqrt();
        for col in 0..((STAGE_W as f32 / dx_bg) as i32 + 2) {
            for row in 0..((STAGE_H as f32 / dy_bg) as i32 + 2) {
                let hx = col as f32 * dx_bg;
                let hy = HEADER_H as f32
                    + row as f32 * dy_bg
                    + if col % 2 == 1 { dy_bg * 0.5 } else { 0.0 };
                if hy >= HEADER_H as f32 - r_bg && hy <= TIMELINE_Y as f32 + r_bg {
                    base.stroke_hex(hx, hy, r_bg - 1.2, 1.0, HONEY, 0.055);
                }
            }
        }

        // Top HUD Header bar
        base.fill_rect(0, 0, EXPORT_W as i32, HEADER_H, BG_PANEL, 1.0);
        base.fill_rect(0, HEADER_H - 2, EXPORT_W as i32, 2, HONEY, 0.35);

        // Header title & goal
        let sid_clean = truncate_chars(&snap.swarm_id, 24);
        base.draw_text_left(24, 14, &format!("SWARM: {sid_clean}"), 2, HONEY, 0.96);
        let goal_line = snap
            .plan
            .goal
            .as_ref()
            .map(|g| truncate_chars(&g.title, 46))
            .unwrap_or_else(|| "MULTI-AGENT BEE HIVE REPLAY".to_string());
        base.draw_text_left(24, 38, &goal_line, 1, TEXT_MUTED, 0.88);

        // Profile legend on top-right
        let legend_profiles = ["1", "2", "3", "4"];
        let mut lx = EXPORT_W as i32 - 340;
        base.draw_text_left(lx, 24, "PROFILES:", 2, TEXT_MUTED, 0.85);
        lx += 120;
        for p in legend_profiles {
            let rgb = color_to_rgb(profile_color(p));
            base.fill_circle(lx as f32, 31.0, 6.5, rgb, 0.95);
            base.draw_text_left(lx + 11, 24, &format!("#{p}"), 2, TEXT_PRIMARY, 0.90);
            lx += 54;
        }

        // Right Live Board Feed panel frame
        base.fill_rect(STAGE_W, HEADER_H, EXPORT_W as i32 - STAGE_W, STAGE_H, BG_PANEL, 1.0);
        base.fill_rect(STAGE_W, HEADER_H, 2, STAGE_H, BORDER_SUBTLE, 0.85);
        base.draw_text_left(STAGE_W + 20, HEADER_H + 16, "LIVE BOARD FEED", 2, HONEY, 0.92);
        base.fill_rect(STAGE_W + 16, HEADER_H + 42, EXPORT_W as i32 - STAGE_W - 32, 1, BORDER_SUBTLE, 0.7);

        // Bottom Full-Width Long Activity Timeline panel frame
        base.fill_rect(0, TIMELINE_Y, EXPORT_W as i32, EXPORT_H as i32 - TIMELINE_Y, BG_PANEL, 1.0);
        base.fill_rect(0, TIMELINE_Y, EXPORT_W as i32, 2, HONEY, 0.35);
        let tl_title = format!("TIMELINE #1..#{}", max_seq as usize);
        base.draw_text_left(TIMELINE_LABEL_X, TIMELINE_Y + 12, &truncate_chars(&tl_title, 18), 2, HONEY, 0.92);

        // Adaptive vertical seq ticks across the 1636px wide timeline (9 evenly spaced ticks)
        let tick_count = 8usize;
        for t in 0..=tick_count {
            let frac = t as f32 / tick_count as f32;
            let x = TIMELINE_TRACK_X + (frac * TIMELINE_TRACK_W as f32).round() as i32;
            let seq_n = if t == 0 {
                1
            } else {
                ((max_seq * frac).round() as usize).max(1)
            };
            base.fill_rect(x, TIMELINE_Y + 36, 1, EXPORT_H as i32 - TIMELINE_Y - 46, BORDER_SUBTLE, 0.45);
            base.draw_text_centered(x as f32, (TIMELINE_Y + 20) as f32, &format!("#{seq_n}"), 2, TEXT_MUTED, 0.85);
        }

        // Pre-draw dim background silhouette of the full sparkline (y: 1004..1064)
        let spark_top = 1004;
        let spark_h = 58;
        base.fill_rect(
            TIMELINE_TRACK_X,
            spark_top - 2,
            TIMELINE_TRACK_W,
            spark_h + 4,
            [14, 17, 23],
            0.85,
        );
        base.draw_text_left(TIMELINE_LABEL_X, spark_top + 20, "MSG DENSITY", 2, TEXT_MUTED, 0.75);
        let bin_w = (TIMELINE_TRACK_W as f32 / SPARKLINE_BINS as f32).max(2.0);
        for (b, &cnt) in spark_bins.iter().enumerate() {
            if cnt == 0 {
                continue;
            }
            let h_px = ((cnt as f32 / spark_max as f32) * (spark_h as f32 - 4.0)).max(2.0) as i32;
            let bx = TIMELINE_TRACK_X + (b as f32 * bin_w) as i32;
            let bw = (bin_w - 1.5).max(1.0) as i32;
            base.fill_rect(bx, spark_top + spark_h - h_px, bw, h_px, BORDER_SUBTLE, 0.45);
        }

        Self {
            snap,
            edges,
            max_seq,
            spark_bins,
            spark_max,
            base_buf: base.buf,
        }
    }
}

fn render_replay_frame_hd(cv: &mut Canvas2D, ctx: &ExportContext<'_>, replay_cursor: f32, phase: f32) {
    cv.copy_from_base(&ctx.base_buf);
    let snap = ctx.snap;
    let max_seq = ctx.max_seq;
    let center = (STAGE_W as f32 * 0.5, HEADER_H as f32 + STAGE_H as f32 * 0.5);

    // 1. Shared chronological birth + organic withering lifecycles
    //    Anchor Boss / Coordinator directly in the central HIVE hub!
    let lifecycles = compute_member_lifecycles(snap, Some(replay_cursor));
    let coord_idx = find_coordinator_idx(snap);
    let total_n = snap.members.len();

    // ONLY born worker agents appear on the rings, in STABLE chronological order (`first_seen_seq`, `orig_idx`)
    let mut born_indices: Vec<usize> = (0..total_n)
        .filter(|&i| Some(i) != coord_idx && lifecycles[i].is_born)
        .collect();
    let born_total = born_indices.len();
    born_indices.sort_by_key(|&i| (lifecycles[i].first_seen_seq.unwrap_or(usize::MAX), i));

    // Separate living agents (inner/mid hive) vs deeply withered husks (outer dormant rim)
    // Keep up to 16 living on inner ring + up to 24 older/withered on outer rim so 80+ agent swarms stay crisp!
    let mut inner_orig: Vec<usize> = Vec::new();
    let mut outer_orig: Vec<usize> = Vec::new();
    for &orig_i in &born_indices {
        if lifecycles[orig_i].vitality >= 0.24 {
            inner_orig.push(orig_i);
        } else if lifecycles[orig_i].vitality > 0.05 {
            outer_orig.push(orig_i);
        }
    }
    if inner_orig.len() > 16 {
        // Keep Leads + most vibrant/recent on the inner ring closest to HIVE
        let mut by_vit = inner_orig.clone();
        by_vit.sort_by(|&a, &b| {
            coordinator_rank(&snap.members[b])
                .cmp(&coordinator_rank(&snap.members[a]))
                .then_with(|| lifecycles[b].vitality.total_cmp(&lifecycles[a].vitality))
                .then_with(|| lifecycles[b].last_seen_seq.cmp(&lifecycles[a].last_seen_seq))
        });
        let keep: HashSet<usize> = by_vit.into_iter().take(16).collect();
        let mut demoted = Vec::new();
        inner_orig.retain(|i| {
            if keep.contains(i) {
                true
            } else {
                demoted.push(*i);
                false
            }
        });
        outer_orig.extend(demoted);
    }
    if outer_orig.len() > 28 {
        // Keep the 28 most recent withered husks on the outer rim
        outer_orig.sort_by(|&a, &b| lifecycles[b].last_seen_seq.cmp(&lifecycles[a].last_seen_seq));
        outer_orig.truncate(28);
        outer_orig.sort_by_key(|&i| (lifecycles[i].first_seen_seq.unwrap_or(usize::MAX), i));
    }

    let inner_count = inner_orig.len();
    let outer_count = outer_orig.len();
    let mut visible_indices = Vec::with_capacity(inner_count + outer_count);
    visible_indices.extend_from_slice(&inner_orig);
    visible_indices.extend_from_slice(&outer_orig);
    let n = visible_indices.len();

    let mut orig_to_vis: HashMap<usize, usize> = HashMap::with_capacity(n);
    for (vis_i, &orig_i) in visible_indices.iter().enumerate() {
        orig_to_vis.insert(orig_i, vis_i);
    }

    // Geometry for 1280x676 main hive stage
    let hub_r = 44.0_f32;
    let node_r = if inner_count > 12 { 28.0 } else { 34.0 };
    let orbit_rx = if outer_count > 0 { 360.0_f32 } else { 420.0_f32 };
    let orbit_ry = if outer_count > 0 { 205.0_f32 } else { 235.0_f32 };
    let outer_rx = 545.0_f32;
    let outer_ry = 290.0_f32;

    let mut node_pts = Vec::with_capacity(n);
    let mut is_outer = Vec::with_capacity(n);
    for (i, &orig_i) in visible_indices.iter().enumerate() {
        let lc = lifecycles[orig_i];
        let (tx, ty, out) = if i < inner_count {
            let a = -PI * 0.5 + TAU * (i as f32) / (inner_count.max(1) as f32);
            let drift = 1.0 + (1.0 - lc.vitality) * 0.08;
            (center.0 + orbit_rx * drift * a.cos(), center.1 + orbit_ry * drift * a.sin(), false)
        } else {
            let oi = i - inner_count;
            let a = -PI * 0.5 + TAU * (oi as f32) / (outer_count.max(1) as f32);
            (center.0 + outer_rx * a.cos(), center.1 + outer_ry * a.sin(), true)
        };
        let bloom = ease_out_back(lc.birth_t);
        node_pts.push((center.0 + (tx - center.0) * bloom, center.1 + (ty - center.1) * bloom));
        is_outer.push(out);
    }

    // Subtle orbital guide ellipses
    if inner_count > 0 {
        draw_ellipse_stroke(cv, center.0, center.1, orbit_rx, orbit_ry, 1.2, BORDER_SUBTLE, 0.30);
    }
    if outer_count > 0 {
        draw_ellipse_stroke(cv, center.0, center.1, outer_rx, outer_ry, 1.0, BORDER_SUBTLE, 0.18);
    }

    // 2. Evaluate edges mapped to visible born nodes
    let mut awake = vec![false; n];
    let mut wake_pulse = vec![0.0_f32; n];
    let mut depart_flash = vec![0.0_f32; n];
    type ExportEdgeKey = (Option<usize>, Option<usize>);
    type ExportEdgeStats = (usize, [u8; 3], usize, f32, usize);
    type ExportActiveFlight = (usize, Option<usize>, Option<usize>, [u8; 3], f32);
    let mut past_edges: HashMap<ExportEdgeKey, ExportEdgeStats> = HashMap::new();
    let mut active_flights: Vec<ExportActiveFlight> = Vec::new();

    for (idx, edge) in ctx.edges.iter().enumerate() {
        let t = replay_cursor - (edge.seq as f32 - 1.0);
        if t < 0.0 {
            continue;
        }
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
        if (p0.0 - p2.0).hypot(p0.1 - p2.1) < 6.0 {
            continue;
        }

        let ecol = color_to_rgb(profile_color(&edge.profile));
        let entry = past_edges
            .entry((vis_from, vis_to))
            .or_insert((0, ecol, idx, t, edge.seq));
        entry.0 += 1;
        if t < entry.3 {
            entry.3 = t;
            entry.1 = ecol;
            entry.4 = edge.seq;
        }

        if let Some(fi) = vis_from && t <= 1.35 {
            awake[fi] = true;
            if t <= 0.28 {
                depart_flash[fi] = depart_flash[fi].max(1.0 - t / 0.28);
            }
        }
        if let Some(ti) = vis_to && (0.85..=2.2).contains(&t) {
            awake[ti] = true;
            if t <= 1.55 {
                wake_pulse[ti] = wake_pulse[ti].max(((t - 0.85) / 0.70).clamp(0.0, 1.0));
            }
        }
        if (0.0..=1.0).contains(&t) {
            active_flights.push((idx, vis_from, vis_to, ecol, t));
        }
    }

    // Draw top-28 historical edges (faded by recency & endpoint vitality)
    let mut sorted_past: Vec<_> = past_edges.into_iter().collect();
    sorted_past.sort_by(|a, b| b.1.4.cmp(&a.1.4).then_with(|| b.1.0.cmp(&a.1.0)));
    for ((from_idx, to_idx), (count, ecol, idx, min_t, _seq)) in sorted_past.into_iter().take(28) {
        let p0 = from_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
        let p2 = to_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
        let v_from = from_idx.map(|i| lifecycles[visible_indices[i]].vitality).unwrap_or(1.0);
        let v_to = to_idx.map(|i| lifecycles[visible_indices[i]].vitality).unwrap_or(1.0);
        let end_vit = v_from.max(v_to).clamp(0.15, 1.0);
        let ctrl = bezier_ctrl(p0, p2, idx);
        let alpha = if min_t <= 1.15 {
            0.78
        } else {
            ((0.20 + (count as f32).ln_1p() * 0.11).min(0.46)) * end_vit
        };
        let width = if min_t <= 1.15 {
            3.0
        } else {
            (1.4 + (count as f32).ln_1p() * 0.4).min(2.8)
        };
        let steps = 24;
        let mut prev = p0;
        for s in 1..=steps {
            let cur = quad_pt(p0, ctrl, p2, s as f32 / steps as f32);
            cv.draw_line(prev.0, prev.1, cur.0, cur.1, width, ecol, alpha);
            prev = cur;
        }
    }

    // 3. Central HIVE Hub (double-ringed hex + rotating golden arc segments)
    let pulse = 0.5 + 0.5 * (phase * 2.4).sin();
    cv.fill_hex(center.0, center.1, hub_r + 12.0 + pulse * 6.0, HONEY, 0.12 + 0.06 * pulse);
    let rot_r = hub_r + 9.0;
    let rot_base = phase * 0.35;
    for seg in 0..6 {
        let a0 = rot_base + seg as f32 * (TAU / 6.0);
        let a1 = a0 + 0.55;
        let mut prev = (center.0 + rot_r * a0.cos(), center.1 + rot_r * a0.sin());
        for st in 1..=6 {
            let a = a0 + (a1 - a0) * (st as f32 / 6.0);
            let cur = (center.0 + rot_r * a.cos(), center.1 + rot_r * a.sin());
            cv.draw_line(prev.0, prev.1, cur.0, cur.1, 2.0, HONEY, 0.48 + 0.22 * pulse);
            prev = cur;
        }
    }
    cv.fill_hex(center.0, center.1, hub_r, [24, 27, 35], 1.0);
    cv.fill_hex(center.0, center.1, hub_r, HONEY, 0.16);
    cv.stroke_hex(center.0, center.1, hub_r, 2.8, HONEY, 0.95);
    cv.stroke_hex(center.0, center.1, hub_r * 0.78, 1.2, HONEY, 0.35);
    cv.draw_text_centered(center.0, center.1 + 14.0, "HIVE", 2, HONEY, 0.96);

    // 4. Agent Hexagon Nodes (chronological bloom + organic withering + cracks + wake bursts)
    let mut active_bees_count = 0usize;
    for (i, &orig_i) in visible_indices.iter().enumerate() {
        let m = &snap.members[orig_i];
        let lc = lifecycles[orig_i];
        let (nx, ny) = node_pts[i];
        let raw_c = profile_color(&m.profile);
        let pcol = color_to_rgb(lerp_color(WITHERED_WAX, raw_c, lc.vitality.powf(0.75)));
        let is_awake = awake[i];
        if is_awake {
            active_bees_count += 1;
        }
        let vis_alpha = (0.40 + 0.60 * lc.vitality) * lc.birth_t.clamp(0.0, 1.0);

        if is_outer[i] {
            let mini_r = 10.0 * (0.65 + 0.35 * lc.vitality);
            cv.fill_hex(nx, ny, mini_r, [22, 25, 32], vis_alpha);
            cv.fill_hex(nx, ny, mini_r, pcol, 0.16 * vis_alpha);
            cv.stroke_hex(nx, ny, mini_r, 1.3, pcol, vis_alpha);
            continue;
        }

        let eff_r = node_r * (0.64 + 0.36 * lc.vitality) * (0.45 + 0.55 * lc.birth_t);

        // Golden spawn beam from central Boss HIVE + birth sprout ring
        if lc.birth_t < 0.99 {
            cv.draw_line(center.0, center.1, nx, ny, 2.8 * (1.0 - lc.birth_t * 0.4), HONEY, (1.0 - lc.birth_t) * 0.80);
            cv.stroke_circle(nx, ny, eff_r + 4.0 + lc.birth_t * 26.0, 2.4, HONEY, (1.0 - lc.birth_t) * 0.85);
        }
        // Departure flash
        if depart_flash[i] > 0.01 {
            let df = depart_flash[i];
            cv.stroke_hex(nx, ny, eff_r + 5.0 + (1.0 - df) * 14.0, 2.2, pcol, df * 0.72);
        }
        // Arrival wake ripple + 6 radial golden pollen sparks
        let wp = wake_pulse[i].max(lc.rebloom_t);
        if wp > 0.01 {
            cv.stroke_circle(nx, ny, eff_r + 6.0 + wp * 28.0, 2.6, HONEY, (1.0 - wp) * 0.88);
            let spark_r = eff_r + 5.0 + wp * 24.0;
            for s in 0..6 {
                let ang = s as f32 * (TAU / 6.0) + orig_i as f32 * 0.4;
                cv.fill_circle(
                    nx + spark_r * ang.cos(),
                    ny + spark_r * ang.sin(),
                    2.6 * (1.0 - wp * 0.4),
                    HONEY,
                    (1.0 - wp) * 0.92,
                );
            }
        }
        if is_awake {
            let ap = 0.5 + 0.5 * (phase * 3.8 + i as f32).sin();
            cv.fill_hex(nx, ny, eff_r + 6.0 + ap * 5.0, EMERALD, 0.16 + 0.10 * ap);
        }

        cv.fill_hex(nx, ny, eff_r, [23, 26, 34], (0.50 + 0.50 * lc.vitality) * lc.birth_t);
        cv.fill_hex(nx, ny, eff_r, pcol, (if is_awake { 0.24 } else { 0.10 }) * vis_alpha);
        cv.stroke_hex(
            nx,
            ny,
            eff_r,
            if is_awake { 2.8 } else { 1.4 + 0.8 * lc.vitality },
            pcol,
            vis_alpha,
        );

        // Organic hairline wax cracks when withering (vitality < 0.58)
        if lc.vitality < 0.58 {
            let crack_k = ((0.58 - lc.vitality) / 0.48).clamp(0.0, 1.0);
            for c_idx in 0..3 {
                let a = (orig_i as f32 * 1.7 + c_idx as f32 * 2.09) % TAU;
                let r1 = eff_r * (0.36 + 0.16 * crack_k);
                let r2 = eff_r * (0.74 + 0.20 * crack_k);
                let x0 = nx + a.cos() * 2.5;
                let y0 = ny + a.sin() * 2.5;
                let x1 = nx + (a + 0.22).cos() * r1;
                let y1 = ny + (a + 0.22).sin() * r1;
                let x2 = nx + a.cos() * r2;
                let y2 = ny + a.sin() * r2;
                cv.draw_line(x0, y0, x1, y1, 1.3, [38, 32, 24], 0.65 * crack_k * lc.birth_t);
                cv.draw_line(x1, y1, x2, y2, 1.2, [38, 32, 24], 0.60 * crack_k * lc.birth_t);
            }
        }

        // Profile badge + @name label
        let prof_label = if m.profile.is_empty() || m.profile == "default" {
            "#1".to_string()
        } else {
            format!("#{}", m.profile)
        };
        cv.draw_text_centered(nx, ny, &prof_label, 2, pcol, vis_alpha);
        let short_name = truncate_chars(&m.name, 13);
        let label_y = ny + eff_r + 16.0;
        cv.draw_text_centered(nx, label_y, &format!("@{short_name}"), 2, TEXT_PRIMARY, vis_alpha);

        // Agent's own bee (foraging when awake, perched sleeping when resting, gone when deeply withered)
        if is_awake {
            let a = phase * 2.1 + i as f32 * 1.9;
            let bx = nx + (eff_r + 15.0) * a.cos();
            let by = ny + (eff_r + 10.0) * (a * 2.0).sin() * 0.65;
            let dx = -(eff_r + 15.0) * a.sin();
            let dy = (eff_r + 10.0) * 2.0 * (a * 2.0).cos() * 0.65;
            draw_bee_raster(cv, bx, by, dy.atan2(dx), phase + i as f32, 1.15, false, false, vis_alpha);
        } else if lc.vitality >= 0.35 {
            draw_bee_raster(
                cv,
                nx + eff_r * 0.68,
                ny - eff_r * 0.68,
                -0.25,
                phase + i as f32,
                1.05,
                true,
                false,
                vis_alpha,
            );
        }
    }

    // 5. One-shot Carrier Bees (cubic ease-in-out + 5-droplet golden pollen wake)
    let had_flights = !active_flights.is_empty();
    for (idx, vis_from, vis_to, ecol, raw_t) in active_flights {
        let p0 = vis_from.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
        let p2 = vis_to.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
        let ctrl = bezier_ctrl(p0, p2, idx);
        let t = ease_in_out_cubic(raw_t);
        for step in 1..=5 {
            let tb = ease_in_out_cubic((raw_t - step as f32 * 0.042).clamp(0.0, 1.0));
            let (px, py) = quad_pt(p0, ctrl, p2, tb);
            let flutter = (phase * 10.0 + step as f32 * 1.3).sin() * 1.8;
            let drop_rgb = [
                ((HONEY[0] as f32 * 0.65 + ecol[0] as f32 * 0.35) as u8),
                ((HONEY[1] as f32 * 0.65 + ecol[1] as f32 * 0.35) as u8),
                ((HONEY[2] as f32 * 0.65 + ecol[2] as f32 * 0.35) as u8),
            ];
            cv.fill_circle(
                px,
                py + flutter,
                (4.4 - step as f32 * 0.65).max(1.2),
                drop_rgb,
                (0.68 - step as f32 * 0.11).max(0.10),
            );
        }
        let (bx, by) = quad_pt(p0, ctrl, p2, t);
        let (tx, ty) = quad_tan(p0, ctrl, p2, t);
        draw_bee_raster(cv, bx, by, ty.atan2(tx), phase + idx as f32 * 1.3, 1.45, false, false, 1.0);
    }

    // 6. Boss Bee in Central HIVE: active lemniscate patrol or curled sleeping with Zzz
    let boss_sleeping = !had_flights && active_bees_count == 0;
    if boss_sleeping {
        let breathe = (phase * 1.45).sin() * 2.2;
        draw_bee_raster(cv, center.0 - 2.0, center.1 - 14.0 + breathe, -0.14, phase * 0.7, 1.88, true, true, 1.0);
    } else {
        let qt = phase * 1.1;
        let qx = center.0 + qt.sin() * 11.0;
        let qy = center.1 - 16.0 + (qt * 2.0).sin() * 4.2;
        let q_heading = ((qt * 2.0).cos() * 8.4).atan2(qt.cos() * 11.0) * 0.22;
        draw_bee_raster(cv, qx, qy, q_heading, phase, 1.88, false, true, 1.0);
    }
    if let Some(ci) = coord_idx {
        let short: String = snap.members[ci].name.chars().take(14).collect();
        let bname = format!("@{short}");
        cv.draw_text_centered(center.0, center.1 + hub_r + 16.0, &bname, 1, HONEY, 0.92);
    }

    // 7. Top HUD Dynamic Counters (center of header bar)
    let cur_seq = (replay_cursor.ceil() as usize).min(max_seq as usize);
    let hud_mid = format!(
        "SEQ #{cur_seq}/#{}   BORN: {born_total}/{total_n}   ACTIVE: {active_bees_count}",
        max_seq as usize
    );
    cv.draw_text_centered(EXPORT_W as f32 * 0.51, 31.0, &hud_mid, 2, TEXT_PRIMARY, 0.94);

    // 8. Right Live Board Feed (latest 8 messages up to replay_cursor)
    render_live_feed(cv, snap, replay_cursor);

    // 9. Bottom Full-Width Long Activity Timeline + Activity Density Sparkline + Playhead
    render_long_timeline(cv, ctx, &lifecycles, replay_cursor);
}

fn render_live_feed(cv: &mut Canvas2D, snap: &SwarmSnapshot, replay_cursor: f32) {
    let feed_x = STAGE_W + 18;
    let feed_w = EXPORT_W as i32 - STAGE_W - 36;
    let clip_seq = replay_cursor + 0.15;

    let recent: Vec<_> = snap
        .messages
        .iter()
        .filter(|m| (m.seq as f32) <= clip_seq)
        .rev()
        .take(8)
        .collect();

    let mut y = HEADER_H + 54;
    let card_h = 72;
    for (idx, msg) in recent.iter().enumerate() {
        let is_newest = idx == 0;
        let alpha = if is_newest {
            1.0
        } else {
            (0.88 - idx as f32 * 0.08).max(0.32)
        };
        let pcol = color_to_rgb(profile_color(&msg.profile));

        cv.fill_rect(feed_x, y, feed_w, card_h - 6, BG_CARD, 0.85 * alpha);
        cv.fill_rect(feed_x, y, if is_newest { 5 } else { 3 }, card_h - 6, if is_newest { HONEY } else { pcol }, alpha);

        // Header line: #seq @author -> @mentions
        let mentions_str = if msg.mentions.is_empty() {
            String::new()
        } else {
            let joined: Vec<String> = msg
                .mentions
                .iter()
                .take(2)
                .map(|m| format!("@{}", truncate_chars(m, 10)))
                .collect();
            format!(" -> {}", joined.join(" "))
        };
        let hdr = format!(
            "#{} @{}{}",
            msg.seq,
            truncate_chars(&msg.author, 14),
            mentions_str
        );
        cv.draw_text_left(feed_x + 12, y + 8, &truncate_chars(&hdr, 48), 2, pcol, alpha);

        // 2-line crisp scale-2 wrapped message preview (Cyrillic + ASCII supported!)
        let clean: String = msg
            .text
            .chars()
            .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
            .collect();
        let line1: String = clean.chars().take(46).collect();
        let rest: String = clean.chars().skip(46).take(46).collect();
        cv.draw_text_left(feed_x + 12, y + 29, &line1, 2, TEXT_PRIMARY, 0.90 * alpha);
        if !rest.trim().is_empty() {
            cv.draw_text_left(feed_x + 12, y + 47, rest.trim_start(), 2, TEXT_MUTED, 0.82 * alpha);
        }

        y += card_h;
    }
}

fn render_long_timeline(
    cv: &mut Canvas2D,
    ctx: &ExportContext<'_>,
    lifecycles: &[MemberLifecycle],
    replay_cursor: f32,
) {
    let snap = ctx.snap;
    let max_seq = ctx.max_seq;
    let clip_seq = replay_cursor + 0.15;

    // Select top 8 born agents by vitality + recency for swimlanes
    let mut rows: Vec<usize> = (0..snap.members.len())
        .filter(|&i| lifecycles[i].is_born)
        .collect();
    rows.sort_by(|&a, &b| {
        lifecycles[b]
            .vitality
            .total_cmp(&lifecycles[a].vitality)
            .then_with(|| lifecycles[b].last_seen_seq.cmp(&lifecycles[a].last_seen_seq))
            .then_with(|| snap.members[a].name.cmp(&snap.members[b].name))
    });
    rows.truncate(8);

    let rows_top = TIMELINE_Y + 42;
    let row_h = 26;

    for (row_i, &orig_i) in rows.iter().enumerate() {
        let m = &snap.members[orig_i];
        let lc = lifecycles[orig_i];
        let cy = rows_top + row_i as i32 * row_h + row_h / 2;
        let raw_c = profile_color(&m.profile);
        let pcol = color_to_rgb(lerp_color(WITHERED_WAX, raw_c, lc.vitality.powf(0.75)));
        let alpha = 0.40 + 0.60 * lc.vitality;

        // Left lane label
        cv.fill_circle((TIMELINE_LABEL_X + 6) as f32, cy as f32, 4.5, pcol, alpha);
        let short = truncate_chars(&m.name, 14);
        cv.draw_text_left(TIMELINE_LABEL_X + 18, cy - 6, &format!("@{short}"), 2, TEXT_PRIMARY, alpha);

        // Swimlane rail
        cv.fill_rect(TIMELINE_TRACK_X, cy - 1, TIMELINE_TRACK_W, 2, BORDER_SUBTLE, 0.35 * alpha);

        // Active span bar (clipped to replay_cursor)
        if let (Some(s0), Some(s1)) = (lc.first_seen_seq, lc.last_seen_seq) {
            let x0 = TIMELINE_TRACK_X
                + (((s0.saturating_sub(1) as f32) / max_seq).clamp(0.0, 1.0) * TIMELINE_TRACK_W as f32) as i32;
            let x1 = TIMELINE_TRACK_X
                + (((s1 as f32) / max_seq).clamp(0.0, 1.0) * TIMELINE_TRACK_W as f32) as i32;
            cv.fill_rect(x0, cy - 4, (x1 - x0).max(5), 8, pcol, 0.34 * alpha);
        }

        // Plot posts & mentions (clipped to replay_cursor)
        let lname = m.name.to_lowercase();
        for msg in &snap.messages {
            if (msg.seq as f32) > clip_seq {
                break;
            }
            let x = TIMELINE_TRACK_X as f32
                + ((msg.seq as f32 / max_seq).clamp(0.0, 1.0) * TIMELINE_TRACK_W as f32);
            if msg.author.to_lowercase() == lname {
                cv.fill_circle(x, cy as f32, 4.2, pcol, alpha);
            } else if msg.mentions.iter().any(|t| t.to_lowercase() == lname) {
                cv.fill_diamond(x, cy as f32, 4.2, HONEY, alpha);
            }
        }
    }

    // Lit portion of the bottom message-density sparkline up to playhead
    let play_frac = (replay_cursor / max_seq).clamp(0.0, 1.0);
    let spark_top = 1004;
    let spark_h = 58;
    let bin_w = (TIMELINE_TRACK_W as f32 / SPARKLINE_BINS as f32).max(2.0);
    let active_bins = ((play_frac * SPARKLINE_BINS as f32).ceil() as usize).min(SPARKLINE_BINS);
    for b in 0..active_bins {
        let cnt = ctx.spark_bins[b];
        if cnt == 0 {
            continue;
        }
        let h_px = ((cnt as f32 / ctx.spark_max as f32) * (spark_h as f32 - 4.0)).max(2.0) as i32;
        let bx = TIMELINE_TRACK_X + (b as f32 * bin_w) as i32;
        let bw = (bin_w - 1.5).max(1.0) as i32;
        cv.fill_rect(bx, spark_top + spark_h - h_px, bw, h_px, HONEY, 0.85);
    }

    // Glowing golden playhead spanning swimlanes + sparkline
    let play_x = TIMELINE_TRACK_X + (play_frac * TIMELINE_TRACK_W as f32).round() as i32;
    cv.fill_rect(play_x - 3, TIMELINE_Y + 36, 7, EXPORT_H as i32 - TIMELINE_Y - 46, HONEY, 0.22);
    cv.fill_rect(play_x - 1, TIMELINE_Y + 36, 3, EXPORT_H as i32 - TIMELINE_Y - 46, HONEY, 0.96);
    cv.fill_diamond(play_x as f32, (TIMELINE_Y + 38) as f32, 6.5, HONEY, 1.0);
}

#[allow(clippy::too_many_arguments)]
fn draw_ellipse_stroke(
    cv: &mut Canvas2D,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    width: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    let segs = 64;
    let mut prev = (cx + rx, cy);
    for i in 1..=segs {
        let a = TAU * (i as f32) / (segs as f32);
        let cur = (cx + rx * a.cos(), cy + ry * a.sin());
        cv.draw_line(prev.0, prev.1, cur.0, cur.1, width, rgb, alpha);
        prev = cur;
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('.');
            out.push('.');
            break;
        }
        out.push(ch);
    }
    out
}

/// Render a single Full HD 1920x1080 RGB24 frame (used by unit tests & visual verification).
#[cfg(test)]
pub fn render_replay_frame_rgb(snap: &SwarmSnapshot, replay_cursor: f32, phase: f32) -> Vec<u8> {
    let ctx = ExportContext::new(snap);
    let mut cv = Canvas2D::from_base(EXPORT_W, EXPORT_H, &ctx.base_buf);
    render_replay_frame_hd(&mut cv, &ctx, replay_cursor, phase);
    cv.buf
}

fn default_export_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        let ru = Path::new(&home).join("Видео");
        if ru.is_dir() {
            return ru;
        }
        let en = Path::new(&home).join("Videos");
        if en.is_dir() {
            return en;
        }
        return PathBuf::from(home);
    }
    PathBuf::from("/tmp")
}

/// Export the swarm replay animation as a Full HD 1920x1080 H.264 MP4 video using ffmpeg.
pub async fn export_swarm_replay_mp4(snap: SwarmSnapshot) -> Result<PathBuf, String> {
    tokio::task::spawn_blocking(move || export_swarm_replay_mp4_sync(&snap))
        .await
        .map_err(|e| format!("Export task failed: {e}"))?
}

pub fn export_swarm_replay_mp4_sync(snap: &SwarmSnapshot) -> Result<PathBuf, String> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let safe_id: String = snap
        .swarm_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let filename = format!(
        "swarm-{}-{ts}.mp4",
        if safe_id.is_empty() { "hive" } else { &safe_id }
    );
    let out_path = default_export_dir().join(filename);

    let ctx = ExportContext::new(snap);
    let total_secs = replay_duration_secs(ctx.max_seq);
    let total_frames = (total_secs * FPS as f32) as usize;

    let mut child = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            &format!("{EXPORT_W}x{EXPORT_H}"),
            "-r",
            &FPS.to_string(),
            "-i",
            "pipe:0",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "20",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(&out_path)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to start ffmpeg: {e}"))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Failed to open ffmpeg stdin".to_string())?;

    // Render frames in parallel batches across CPU cores, then stream sequentially to ffmpeg
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(2, 8);
    let mut bufs: Vec<Canvas2D> = (0..workers)
        .map(|_| Canvas2D::from_base(EXPORT_W, EXPORT_H, &ctx.base_buf))
        .collect();

    let mut frame_idx = 0usize;
    while frame_idx < total_frames {
        let batch_len = (total_frames - frame_idx).min(workers);
        std::thread::scope(|s| {
            for (slot_i, cv) in bufs.iter_mut().take(batch_len).enumerate() {
                let f = frame_idx + slot_i;
                let ctx_ref = &ctx;
                s.spawn(move || {
                    let phase = f as f32 / FPS as f32;
                    let progress = (f as f32 / total_frames.max(1) as f32) * (ctx_ref.max_seq + 0.8);
                    render_replay_frame_hd(cv, ctx_ref, progress, phase);
                });
            }
        });
        for cv in bufs.iter().take(batch_len) {
            stdin
                .write_all(&cv.buf)
                .map_err(|e| format!("Failed writing video frame to ffmpeg: {e}"))?;
        }
        frame_idx += batch_len;
    }
    drop(stdin);

    let out = child
        .wait_with_output()
        .map_err(|e| format!("ffmpeg wait failed: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("ffmpeg failed: {}", err.trim()));
    }
    Ok(out_path)
}

/// 5x7 uppercase ASCII + Russian Cyrillic bitmap font for crisp 1080p MP4 overlays.
fn bitmap_glyph(ch: char) -> [u8; 7] {
    let up = ch.to_uppercase().next().unwrap_or(ch);
    match up {
        // Latin uppercase
        'A' | 'А' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' | 'В' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' | 'С' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' | 'Е' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'Ё' => [0b01010, 0b11111, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' | 'Н' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' | 'К' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' | 'М' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' | 'О' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' | 'Р' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' | 'Т' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' | 'Х' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        // Cyrillic-specific letters
        'Б' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b11110],
        'Г' => [0b11111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000],
        'Д' => [0b00110, 0b01010, 0b01010, 0b01010, 0b01010, 0b11111, 0b10001],
        'Ж' => [0b10101, 0b10101, 0b01110, 0b00100, 0b01110, 0b10101, 0b10101],
        'З' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        'И' => [0b10001, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b10001],
        'Й' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b10001],
        'Л' => [0b00111, 0b01001, 0b01001, 0b01001, 0b01001, 0b10001, 0b10001],
        'П' => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001],
        'У' => [0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        'Ф' => [0b00100, 0b01110, 0b10101, 0b10101, 0b01110, 0b00100, 0b00100],
        'Ц' => [0b10010, 0b10010, 0b10010, 0b10010, 0b10010, 0b11111, 0b00001],
        'Ч' => [0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b00001],
        'Ш' => [0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b11111],
        'Щ' => [0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b11111, 0b00001],
        'Ъ' => [0b11000, 0b01000, 0b01000, 0b01110, 0b01001, 0b01001, 0b01110],
        'Ы' => [0b10001, 0b10001, 0b10001, 0b11101, 0b10011, 0b10011, 0b11101],
        'Ь' => [0b10000, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b11110],
        'Э' => [0b01110, 0b10001, 0b00001, 0b01111, 0b00001, 0b10001, 0b01110],
        'Ю' => [0b10010, 0b10101, 0b10101, 0b11101, 0b10101, 0b10101, 0b10010],
        'Я' => [0b01111, 0b10001, 0b10001, 0b01111, 0b00101, 0b01001, 0b10001],
        // Digits
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        // Punctuation & symbols
        '#' => [0b01010, 0b11111, 0b01010, 0b01010, 0b11111, 0b01010, 0b00000],
        '@' => [0b01110, 0b10001, 0b10111, 0b10101, 0b10110, 0b10000, 0b01110],
        '-' | '—' | '–' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '/' => [0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b00000, 0b00000],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '.' | '·' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        '?' => [0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0b00000, 0b00100],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        ']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        '>' => [0b10000, 0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0b10000],
        '<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '=' => [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        _ => [0; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swarm_viz::build_demo_snapshot;

    #[test]
    fn renders_1080p_replay_frame_with_non_uniform_pixels() {
        let snap = build_demo_snapshot(1.0);
        let buf = render_replay_frame_rgb(&snap, 3.4, 2.2);
        assert_eq!(buf.len(), EXPORT_W * EXPORT_H * 3);
        let first = [buf[0], buf[1], buf[2]];
        assert!(buf.as_chunks::<3>().0.iter().any(|px| *px != first));
    }

    #[test]
    fn chronological_export_differs_between_early_and_late_cursor() {
        let snap = build_demo_snapshot(1.0);
        let early = render_replay_frame_rgb(&snap, 0.4, 0.5);
        let late = render_replay_frame_rgb(&snap, 7.5, 4.0);
        assert_ne!(early, late);
    }

    #[test]
    fn cyrillic_bitmap_glyphs_are_non_empty() {
        for ch in ['У', 'Л', 'Е', 'Й', 'П', 'Ч', 'Ё', 'Я', 'Ж'] {
            assert!(
                bitmap_glyph(ch).iter().any(|&row| row != 0),
                "missing glyph for {ch}"
            );
        }
    }

    #[test]
    fn optional_render_1080p_preview_ppm() {
        let Ok(out_path) = std::env::var("SWARM_EXPORT_PREVIEW_OUT") else {
            return;
        };
        let mut snap = build_demo_snapshot(2.5);
        snap.swarm_id = "work-3-to-14-v2".into();
        if let Some(g) = snap.plan.goal.as_mut() {
            g.title = "Body-v20 HD Topology + 93/93 QA Audit".into();
        }
        // Add extra historical messages & late-born agents to showcase chronological birth + organic withering
        snap.members.push(crate::ipc_swarm::SwarmMember {
            name: "sculptor-2".into(),
            role: "JCM Sculpt".into(),
            profile: "2".into(),
            state: "working".into(),
            last_post_seq: 92,
            wake_count: 5,
            ..Default::default()
        });
        snap.members.push(crate::ipc_swarm::SwarmMember {
            name: "integrator-4".into(),
            role: "Final QA".into(),
            profile: "4".into(),
            state: "working".into(),
            last_post_seq: 95,
            wake_count: 4,
            ..Default::default()
        });
        snap.members.push(crate::ipc_swarm::SwarmMember {
            name: "future-late".into(),
            role: "Post-Audit".into(),
            profile: "3".into(),
            state: "waiting".into(),
            last_post_seq: 118,
            wake_count: 1,
            ..Default::default()
        });
        snap.head_seq = 120;
        for seq in 10..=120 {
            let (author, profile, target, text) = match seq % 5 {
                0 => ("queen-1", "default", "sculptor-2", "Координация рендера локтей и коленей L2"),
                1 => ("sculptor-2", "2", "integrator-4", "Скульптинг JCM завершён, 0 FAIL на шпагатах"),
                2 => ("integrator-4", "4", "queen-1", "Сборка HD-топологии 19017 вершин готова"),
                3 if seq < 40 => ("backend-3", "3", "coder-3", "Синхронизация буфера IPC и сокетов"),
                4 if seq >= 116 => ("future-late", "3", "queen-1", "Финальная приёмка всех 50 рендеров"),
                _ => ("coder-3", "3", "integrator-4", "Проверка визуальных артефактов и таймлайна"),
            };
            snap.messages.push(crate::ipc_swarm::SwarmBoardMessage {
                seq,
                author: author.into(),
                profile: profile.into(),
                channel: "main".into(),
                text: text.into(),
                mentions: vec![target.into()],
                ..Default::default()
            });
        }
        // Render at cursor = 94.5: future-late (#116) is NOT born yet, reviewer-2 (#5) & qa-4 (#6) are withered!
        let rgb = render_replay_frame_rgb(&snap, 94.5, 18.4);
        let header = format!("P6\n{EXPORT_W} {EXPORT_H}\n255\n");
        let mut bytes = Vec::with_capacity(header.len() + rgb.len());
        bytes.extend_from_slice(header.as_bytes());
        bytes.extend_from_slice(&rgb);
        std::fs::write(&out_path, bytes).expect("write 1080p preview ppm");
    }
}
