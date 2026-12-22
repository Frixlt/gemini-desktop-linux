use std::f32::consts::{PI, TAU};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ipc_swarm::SwarmSnapshot;
use crate::swarm_viz::{extract_edges, profile_color};

const W: usize = 720;
const H: usize = 540;
const FPS: usize = 30;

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

    fn clear(&mut self, rgb: [u8; 3]) {
        for px in self.buf.as_chunks_mut::<3>().0 {
            *px = rgb;
        }
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || alpha <= 0.001 {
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
        let min_x = (cx - r - 1.0).floor() as i32;
        let max_x = (cx + r + 1.0).ceil() as i32;
        let min_y = (cy - r - 1.0).floor() as i32;
        let max_y = (cy + r + 1.0).ceil() as i32;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let d = (x as f32 - cx).hypot(y as f32 - cy);
                if d <= r + 0.8 {
                    let cov = (r + 0.8 - d).clamp(0.0, 1.0);
                    self.blend_px(x, y, rgb, alpha * cov);
                }
            }
        }
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, rgb: [u8; 3], alpha: f32) {
        let half = thickness * 0.5;
        let min_x = (cx - r - half - 1.5).floor() as i32;
        let max_x = (cx + r + half + 1.5).ceil() as i32;
        let min_y = (cy - r - half - 1.5).floor() as i32;
        let max_y = (cy + r + half + 1.5).ceil() as i32;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let d = ((x as f32 - cx).hypot(y as f32 - cy) - r).abs();
                if d <= half + 0.8 {
                    let cov = (half + 0.8 - d).clamp(0.0, 1.0);
                    self.blend_px(x, y, rgb, alpha * cov);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, rgb: [u8; 3], alpha: f32) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let steps = dx.hypot(dy).ceil().max(1.0) as i32;
        let r = (width * 0.5).max(0.6);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            self.fill_circle(x0 + dx * t, y0 + dy * t, r, rgb, alpha);
        }
    }

    fn fill_hex(&mut self, cx: f32, cy: f32, r: f32, rgb: [u8; 3], alpha: f32) {
        let verts = hex_verts(cx, cy, r);
        let min_x = (cx - r - 1.0).floor() as i32;
        let max_x = (cx + r + 1.0).ceil() as i32;
        let min_y = (cy - r - 1.0).floor() as i32;
        let max_y = (cy + r + 1.0).ceil() as i32;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                if point_in_convex_poly(x as f32, y as f32, &verts) {
                    self.blend_px(x, y, rgb, alpha);
                }
            }
        }
    }

    fn stroke_hex(&mut self, cx: f32, cy: f32, r: f32, width: f32, rgb: [u8; 3], alpha: f32) {
        let verts = hex_verts(cx, cy, r);
        for i in 0..6 {
            let (x0, y0) = verts[i];
            let (x1, y1) = verts[(i + 1) % 6];
            self.draw_line(x0, y0, x1, y1, width, rgb, alpha);
        }
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, rgb: [u8; 3], alpha: f32) {
        for py in y..(y + h) {
            for px in x..(x + w) {
                self.blend_px(px, py, rgb, alpha);
            }
        }
    }

    fn draw_text_centered(&mut self, cx: f32, cy: f32, text: &str, scale: i32, rgb: [u8; 3], alpha: f32) {
        let char_w = 6 * scale;
        let total_w = text.chars().count() as i32 * char_w;
        let mut x = cx as i32 - total_w / 2;
        let y = cy as i32 - (7 * scale) / 2;
        for ch in text.chars() {
            let glyph = bitmap_glyph(ch);
            for (row_idx, bits) in glyph.iter().enumerate() {
                for col_idx in 0..5 {
                    if (bits >> (4 - col_idx)) & 1 == 1 {
                        self.fill_rect(
                            x + col_idx * scale,
                            y + row_idx as i32 * scale,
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
    let bend = (len * 0.22).clamp(22.0, 68.0) * sign;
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
) {
    let (s, c) = heading.sin_cos();
    let rot = |lx: f32, ly: f32| -> (f32, f32) { (cx + lx * c - ly * s, cy + lx * s + ly * c) };

    // Wings
    let flap = if sleeping { 0.15 } else { (anim_t * 22.0).sin() * 0.45 };
    let wing_rgb = [225, 245, 255];
    for sign in [-1.0_f32, 1.0_f32] {
        let wy = sign * (if sleeping { 3.2 } else { 5.2 + flap * 3.0 }) * scale;
        let (wx, wy_r) = rot(-scale, wy);
        cv.fill_circle(wx, wy_r, 3.6 * scale, wing_rgb, if sleeping { 0.42 } else { 0.72 });
    }

    // Golden body + stripes
    let gold = [248, 196, 47];
    let dark = [35, 24, 12];
    let (b1x, b1y) = rot(-3.0 * scale, 0.0);
    let (b2x, b2y) = rot(0.0, 0.0);
    let (b3x, b3y) = rot(3.0 * scale, 0.0);
    cv.fill_circle(b1x, b1y, 4.2 * scale, gold, 1.0);
    cv.fill_circle(b2x, b2y, 4.6 * scale, gold, 1.0);
    cv.fill_circle(b3x, b3y, 4.0 * scale, gold, 1.0);

    for sx in [-2.4 * scale, 1.3 * scale] {
        let (p0x, p0y) = rot(sx, -3.8 * scale);
        let (p1x, p1y) = rot(sx, 3.8 * scale);
        cv.draw_line(p0x, p0y, p1x, p1y, 2.0 * scale, dark, 0.95);
    }

    // Head
    let (hx, hy) = rot(6.2 * scale, 0.0);
    cv.fill_circle(hx, hy, 2.7 * scale, dark, 1.0);

    // Optional Queen crown
    if is_queen {
        let (qx, qy) = rot(5.5 * scale, -4.5 * scale);
        cv.fill_circle(qx, qy, 2.3 * scale, [255, 226, 95], 1.0);
    }

    // Sleeping Zzz bubbles
    if sleeping {
        let drift = (anim_t * 1.4) % 1.0;
        cv.draw_text_centered(
            cx + 12.0 * scale,
            cy - (10.0 + drift * 9.0) * scale,
            "Z",
            1,
            [180, 210, 255],
            (1.0 - drift).clamp(0.15, 0.9),
        );
    }
}

fn render_replay_frame(cv: &mut Canvas2D, snap: &SwarmSnapshot, replay_cursor: f32, max_seq: f32, phase: f32) {
    cv.clear([18, 20, 25]);
    let center = (W as f32 * 0.5, H as f32 * 0.46);
    let honey = [245, 184, 46];
    let emerald = [52, 211, 153];
    let muted = [130, 140, 158];

    // Subtle honeycomb grid
    let r_bg = 24.0_f32;
    let dx_bg = r_bg * 1.5;
    let dy_bg = r_bg * 3.0_f32.sqrt();
    for col in 0..((W as f32 / dx_bg) as i32 + 2) {
        for row in 0..((H as f32 / dy_bg) as i32 + 2) {
            let hx = col as f32 * dx_bg;
            let hy = row as f32 * dy_bg + if col % 2 == 1 { dy_bg * 0.5 } else { 0.0 };
            cv.stroke_hex(hx, hy, r_bg - 1.0, 1.0, honey, 0.06);
        }
    }

    let n = snap.members.len();
    let hub_r = 34.0_f32;
    let node_r = 28.0_f32;
    let orbit_rx = 230.0_f32;
    let orbit_ry = 155.0_f32;

    let mut node_pts = Vec::with_capacity(n);
    for i in 0..n {
        let a = -PI * 0.5 + TAU * (i as f32) / (n.max(1) as f32);
        node_pts.push((center.0 + orbit_rx * a.cos(), center.1 + orbit_ry * a.sin()));
    }

    // Track which nodes are currently awake/waking in replay
    let edges = extract_edges(snap);
    let mut awake = vec![false; n];
    let mut wake_pulse = vec![0.0_f32; n];

    type ExportEdgeKey = (Option<usize>, Option<usize>);
    type ExportEdgeStats = (usize, [u8; 3], usize, f32);
    let mut past_edges: std::collections::HashMap<ExportEdgeKey, ExportEdgeStats> =
        std::collections::HashMap::new();
    for (idx, edge) in edges.iter().enumerate() {
        let p0 = edge.from_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
        let p2 = edge.to_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
        if (p0.0 - p2.0).hypot(p0.1 - p2.1) < 6.0 {
            continue;
        }
        let t = replay_cursor - (edge.seq as f32 - 1.0);
        if t < 0.0 {
            continue;
        }
        let ecol = color_to_rgb(profile_color(&edge.profile));
        let entry = past_edges
            .entry((edge.from_idx, edge.to_idx))
            .or_insert((0, ecol, idx, t));
        entry.0 += 1;
        if t < entry.3 {
            entry.3 = t;
            entry.1 = ecol;
        }
        if let Some(fi) = edge.from_idx && t <= 1.4 {
            awake[fi] = true;
        }
        if let Some(ti) = edge.to_idx && (0.85..=2.2).contains(&t) {
            awake[ti] = true;
            if t <= 1.5 {
                wake_pulse[ti] = ((t - 0.85) / 0.65).clamp(0.0, 1.0);
            }
        }
    }
    for ((from_idx, to_idx), (count, ecol, idx, min_t)) in past_edges {
        let p0 = from_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
        let p2 = to_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
        let ctrl = bezier_ctrl(p0, p2, idx);
        let steps = 28;
        let alpha = if min_t <= 1.2 {
            0.72
        } else {
            (0.24 + (count as f32).ln_1p() * 0.14).min(0.55)
        };
        let width = (1.6 + (count as f32).ln_1p() * 0.45).min(3.2);
        let mut prev = p0;
        for s in 1..=steps {
            let cur = quad_pt(p0, ctrl, p2, s as f32 / steps as f32);
            cv.draw_line(prev.0, prev.1, cur.0, cur.1, width, ecol, alpha);
            prev = cur;
        }
    }

    // Central HIVE hexagon
    let pulse = 0.5 + 0.5 * (phase * 2.5).sin();
    cv.fill_hex(center.0, center.1, hub_r + 7.0 + pulse * 4.0, honey, 0.14);
    cv.fill_hex(center.0, center.1, hub_r, [26, 28, 35], 1.0);
    cv.fill_hex(center.0, center.1, hub_r, honey, 0.16);
    cv.stroke_hex(center.0, center.1, hub_r, 2.4, honey, 0.95);
    cv.draw_text_centered(center.0, center.1 + 10.0, "HIVE", 2, honey, 0.95);

    // Agent Hex Nodes + Sleeping/Awake bees
    for (i, m) in snap.members.iter().enumerate() {
        let (nx, ny) = node_pts[i];
        let pcol = color_to_rgb(profile_color(&m.profile));
        let is_awake = awake[i];

        if wake_pulse[i] > 0.01 {
            let wp = wake_pulse[i];
            cv.stroke_circle(nx, ny, node_r + 6.0 + wp * 22.0, 2.5, honey, (1.0 - wp) * 0.85);
        }
        if is_awake {
            cv.fill_hex(nx, ny, node_r + 6.0, emerald, 0.18);
        }
        cv.fill_hex(nx, ny, node_r, [24, 27, 34], 1.0);
        cv.fill_hex(nx, ny, node_r, pcol, if is_awake { 0.22 } else { 0.10 });
        cv.stroke_hex(nx, ny, node_r, if is_awake { 2.4 } else { 1.6 }, pcol, 0.92);

        let prof_label = if m.profile.is_empty() || m.profile == "default" {
            "#1".to_string()
        } else {
            format!("#{}", m.profile)
        };
        cv.draw_text_centered(nx, ny, &prof_label, 2, pcol, 0.95);
        let short_name: String = m.name.chars().take(12).collect();
        cv.draw_text_centered(nx, ny + node_r + 14.0, &format!("@{short_name}"), 1, [225, 232, 245], 0.92);

        if is_awake {
            let a = phase * 2.1 + i as f32 * 1.9;
            let bx = nx + (node_r + 12.0) * a.cos();
            let by = ny + (node_r + 8.0) * (a * 2.0).sin() * 0.65;
            let dx = -(node_r + 12.0) * a.sin();
            let dy = (node_r + 8.0) * 2.0 * (a * 2.0).cos() * 0.65;
            draw_bee_raster(cv, bx, by, dy.atan2(dx), phase + i as f32, 1.0, false, false);
        } else {
            // Perched sleeping bee with Zzz
            draw_bee_raster(cv, nx + node_r * 0.65, ny - node_r * 0.65, -0.25, phase + i as f32, 0.95, true, false);
        }
    }

    // One-shot carrier bees ONLY for currently flying messages (0.0 <= t <= 1.0)
    for (idx, edge) in edges.iter().enumerate() {
        let t = replay_cursor - (edge.seq as f32 - 1.0);
        if !(0.0..=1.0).contains(&t) {
            continue;
        }
        let p0 = edge.from_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
        let p2 = edge.to_idx.and_then(|i| node_pts.get(i).copied()).unwrap_or(center);
        if (p0.0 - p2.0).hypot(p0.1 - p2.1) < 6.0 {
            continue;
        }
        let ctrl = bezier_ctrl(p0, p2, idx);
        for step in 1..=4 {
            let tb = (t - step as f32 * 0.045).clamp(0.0, 1.0);
            let (px, py) = quad_pt(p0, ctrl, p2, tb);
            cv.fill_circle(px, py, (3.4 - step as f32 * 0.6).max(1.0), honey, 0.55 - step as f32 * 0.11);
        }
        let (bx, by) = quad_pt(p0, ctrl, p2, t);
        let (tx, ty) = quad_tan(p0, ctrl, p2, t);
        draw_bee_raster(cv, bx, by, ty.atan2(tx), phase + idx as f32 * 1.3, 1.25, false, false);
    }

    // Queen Bee at central HIVE
    let qx = center.0 + (phase * 1.1).cos() * 6.0;
    let qy = center.1 - 14.0 + (phase * 2.2).sin() * 3.0;
    draw_bee_raster(cv, qx, qy, (phase * 1.1).sin() * -0.2, phase, 1.35, false, true);

    // Bottom HUD bar: swarm ID + replay progress bar + #seq
    let bar_y = H as i32 - 34;
    cv.fill_rect(24, bar_y, W as i32 - 48, 8, [40, 44, 56], 0.9);
    let frac = (replay_cursor / max_seq.max(1.0)).clamp(0.0, 1.0);
    let fill_w = ((W as f32 - 48.0) * frac) as i32;
    cv.fill_rect(24, bar_y, fill_w.max(4), 8, honey, 0.95);
    let title = format!(
        "SWARM {}  #{}/#{}",
        snap.swarm_id.chars().take(18).collect::<String>(),
        replay_cursor.ceil() as usize,
        max_seq.max(1.0) as usize
    );
    cv.draw_text_centered(W as f32 * 0.5, (bar_y - 14) as f32, &title, 1, muted, 0.95);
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

/// Export the swarm replay animation as an H.264 MP4 video using ffmpeg.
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

    let max_seq = snap
        .head_seq
        .max(snap.messages.last().map(|m| m.seq).unwrap_or(1))
        .max(1) as f32;
    let total_secs = (max_seq * 1.25 + 1.5).clamp(4.0, 28.0);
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
            &format!("{W}x{H}"),
            "-r",
            &FPS.to_string(),
            "-i",
            "pipe:0",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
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
    let mut cv = Canvas2D::new(W, H);

    for f in 0..total_frames {
        let phase = f as f32 / FPS as f32;
        let progress = (f as f32 / total_frames.max(1) as f32) * (max_seq + 0.8);
        render_replay_frame(&mut cv, snap, progress, max_seq, phase);
        stdin
            .write_all(&cv.buf)
            .map_err(|e| format!("Failed writing video frame to ffmpeg: {e}"))?;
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

/// Minimal 5x7 uppercase/ASCII bitmap font for exported MP4 overlays.
fn bitmap_glyph(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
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
        '#' => [0b01010, 0b11111, 0b01010, 0b01010, 0b11111, 0b01010, 0b00000],
        '@' => [0b01110, 0b10001, 0b10111, 0b10101, 0b10110, 0b10000, 0b01110],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '/' => [0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b00000, 0b00000],
        _ => [0; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swarm_viz::build_demo_snapshot;

    #[test]
    fn renders_replay_frame_with_non_uniform_pixels() {
        let snap = build_demo_snapshot(1.0);
        let mut cv = Canvas2D::new(W, H);
        render_replay_frame(&mut cv, &snap, 3.4, 9.0, 2.2);
        let first = [cv.buf[0], cv.buf[1], cv.buf[2]];
        assert!(cv.buf.as_chunks::<3>().0.iter().any(|px| *px != first));
    }
}
