#![allow(unused_imports)]
use super::*;
use crate::i18n::{Locale, t};
use crate::quick::Ask;
use iced::futures::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Proxy, connection, interface};


/// Generates a transparent full-bleed 4-color gradient Gemini sparkle icon in SNI format (big-endian ARGB32).
/// Matches `assets/gemini-ui.svg` even on tray hosts without an icon cache or that prefer pixmaps.
pub(super) fn render_gemini_tray_icon(size: i32) -> PixmapEntry {
    let w = size.max(16) as usize;
    let h = w;
    let mut bytes = Vec::with_capacity(w * h * 4);
    let half = (w as f32) * 0.5;
    // 2x2 supersampling reduces edge aliasing.
    let offsets = [(-0.25f32, -0.25f32), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)];
    let star_threshold = 0.95f32.powf(0.66);

    let radial_alpha = |u: f32, v: f32, cx: f32, cy: f32, radius: f32, peak: f32| -> f32 {
        let dist = ((u - cx).hypot(v - cy) / radius).clamp(0.0, 1.0);
        if dist >= 1.0 {
            0.0
        } else {
            let t = 1.0 - dist;
            (t * t * (3.0 - 2.0 * t)) * peak
        }
    };

    for py in 0..h {
        for px in 0..w {
            let mut acc_a = 0.0f32;
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;

            for (ox, oy) in offsets {
                let nx = ((px as f32 + 0.5 + ox) - half) / half;
                let ny = ((py as f32 + 0.5 + oy) - half) / half;
                // Rounded 4-point sparkle silhouette filling 95% of the canvas
                let d = nx.abs().powf(0.66) + ny.abs().powf(0.66);
                if d <= star_threshold {
                    let edge = ((star_threshold - d) * 16.0).clamp(0.0, 1.0);
                    let u = (nx + 1.0) * 0.5;
                    let v = (ny + 1.0) * 0.5;

                    // 4-color radial gradient blending matching assets/gemini-ui.svg
                    let mut r = 59.0f32;
                    let mut g = 130.0f32;
                    let mut b = 246.0f32;

                    let ar = radial_alpha(u, v, 0.46, 0.14, 0.54, 0.96);
                    r += (234.0 - r) * ar;
                    g += (67.0 - g) * ar;
                    b += (53.0 - b) * ar;

                    let ag = radial_alpha(u, v, 0.46, 0.88, 0.54, 0.96);
                    r += (15.0 - r) * ag;
                    g += (168.0 - g) * ag;
                    b += (88.0 - b) * ag;

                    let ay = radial_alpha(u, v, 0.12, 0.50, 0.48, 0.98);
                    r += (249.0 - r) * ay;
                    g += (171.0 - g) * ay;
                    b += (0.0 - b) * ay;

                    acc_a += edge;
                    acc_r += r * edge;
                    acc_g += g * edge;
                    acc_b += b * edge;
                }
            }

            let alpha = (acc_a / 4.0).clamp(0.0, 1.0);
            if alpha <= 0.001 {
                bytes.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let inv = 1.0 / acc_a;
                let a = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
                let r = (acc_r * inv).round().clamp(0.0, 255.0) as u8;
                let g = (acc_g * inv).round().clamp(0.0, 255.0) as u8;
                let b = (acc_b * inv).round().clamp(0.0, 255.0) as u8;
                bytes.extend_from_slice(&[a, r, g, b]);
            }
        }
    }

    if let Some(badge) = crate::ipc::active_profile() {
        draw_profile_badge_on_argb(w, h, &mut bytes, &badge);
    }
    (w as i32, h as i32, bytes)
}
pub(super) fn draw_profile_badge_on_argb(w: usize, h: usize, bytes: &mut [u8], badge: &str) {
    let Some(ch) = badge.trim().chars().next() else {
        return;
    };
    let ch = ch.to_ascii_uppercase();
    // 5x7 bitmap glyphs for digits 0-9 and letters A-Z fallback
    let glyph: [u8; 7] = match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        _ => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
    };

    let radius = (w as f32 * 0.28).max(6.0);
    let cx = w as f32 - radius - 0.5;
    let cy = h as f32 - radius - 0.5;

    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= radius {
                let idx = (y * w + x) * 4;
                if dist >= radius - 1.2 {
                    // Crisp light border
                    bytes[idx] = 255;
                    bytes[idx + 1] = 235;
                    bytes[idx + 2] = 240;
                    bytes[idx + 3] = 250;
                } else {
                    // High-contrast dark pill background
                    bytes[idx] = 255;
                    bytes[idx + 1] = 22;
                    bytes[idx + 2] = 24;
                    bytes[idx + 3] = 30;
                }
            }
        }
    }

    let gw = (radius * 1.05).max(5.0);
    let gh = (radius * 1.30).max(7.0);
    let x0 = (cx - gw * 0.5).round() as isize;
    let y0 = (cy - gh * 0.5).round() as isize;
    let x1 = (cx + gw * 0.5).round() as isize;
    let y1 = (cy + gh * 0.5).round() as isize;
    let span_x = (x1 - x0).max(1) as f32;
    let span_y = (y1 - y0).max(1) as f32;

    for py in y0..y1 {
        if py < 0 || py >= h as isize {
            continue;
        }
        let gy = (((py - y0) as f32 / span_y) * 7.0).floor().clamp(0.0, 6.0) as usize;
        let row_bits = glyph[gy];
        for px in x0..x1 {
            if px < 0 || px >= w as isize {
                continue;
            }
            let gx = (((px - x0) as f32 / span_x) * 5.0).floor().clamp(0.0, 4.0) as usize;
            if (row_bits >> (4 - gx)) & 1 == 1 {
                let idx = (py as usize * w + px as usize) * 4;
                bytes[idx] = 255;
                bytes[idx + 1] = 255;
                bytes[idx + 2] = 255;
                bytes[idx + 3] = 255;
            }
        }
    }
}
pub(super) async fn register_with_watcher(conn: &Connection, service_name: &str) -> bool {
    let Ok(proxy) = Proxy::new(conn, WATCHER_BUS_NAME, WATCHER_OBJ_PATH, WATCHER_IFACE).await
    else {
        return false;
    };

    let registered = if proxy
        .call::<_, _, ()>("RegisterStatusNotifierItem", &(service_name,))
        .await
        .is_ok()
    {
        true
    } else {
        proxy
            .call::<_, _, ()>("RegisterStatusNotifierItem", &(SNI_OBJ_PATH,))
            .await
            .is_ok()
    };

    if !registered {
        return false;
    }

    // Check whether a host is actually attached; if property lookup fails, trust the registration result.
    proxy
        .get_property::<bool>("IsStatusNotifierHostRegistered")
        .await
        .unwrap_or(true)
}
/// Runs the D-Bus SNI + DBusMenu + single-instance activation service as a background stream.
/// Wakes only on D-Bus socket and watch channel events while idle, so polling overhead is zero.
pub fn run_tray_service() -> impl iced::futures::Stream<Item = TrayEvent> {
    iced::stream::channel(
        32,
        |mut out: iced::futures::channel::mpsc::Sender<TrayEvent>| async move {
            let shared = Arc::new(Mutex::new(SharedTrayState {
                snapshot: TraySnapshot::default(),
                revision: 1,
            }));
            let (action_tx, mut action_rx) = mpsc::unbounded_channel::<TrayAction>();
            let (snap_tx, mut snap_rx) = watch::channel(TraySnapshot::default());

            let icon_theme_path = resolve_icon_theme_path();
            let icon_theme_paths = if icon_theme_path.is_empty() {
                Vec::new()
            } else {
                vec![icon_theme_path.clone()]
            };

            let sni = StatusNotifierItem {
                state: Arc::clone(&shared),
                action_tx: action_tx.clone(),
                icon_pixmap: vec![
                    render_gemini_tray_icon(24),
                    render_gemini_tray_icon(32),
                    render_gemini_tray_icon(48),
                    render_gemini_tray_icon(64),
                ],
                icon_theme_path,
            };
            let menu = DBusMenu {
                state: Arc::clone(&shared),
                action_tx: action_tx.clone(),
                icon_theme_paths,
            };
            let bridge = SingleInstanceBridge { action_tx };

            let sni_bus_name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
            let Ok(builder) = connection::Builder::session() else {
                let _ = out
                    .send(TrayEvent::Ready {
                        available: false,
                        updater: None,
                    })
                    .await;
                std::future::pending::<()>().await;
                return;
            };

            let builder = match builder
                .serve_at(SNI_OBJ_PATH, sni)
                .and_then(|b| b.serve_at(MENU_OBJ_PATH, menu))
                .and_then(|b| {
                    let obj_path = single_instance_obj_path(crate::ipc::active_profile().as_deref());
                    b.serve_at(obj_path, bridge)
                })
            {
                Ok(b) => b,
                Err(_) => {
                    let _ = out
                        .send(TrayEvent::Ready {
                            available: false,
                            updater: None,
                        })
                        .await;
                    std::future::pending::<()>().await;
                    return;
                }
            };

            let Ok(conn) = builder.build().await else {
                let _ = out
                    .send(TrayEvent::Ready {
                        available: false,
                        updater: None,
                    })
                    .await;
                std::future::pending::<()>().await;
                return;
            };

            // Request single-instance and SNI bus names (continue even if already owned).
            let instance_bus_name =
                single_instance_bus_name(crate::ipc::active_profile().as_deref());
            let _ = conn.request_name(instance_bus_name.as_str()).await;
            let _ = conn.request_name(sni_bus_name.as_str()).await;

            let initial_available = register_with_watcher(&conn, &sni_bus_name).await;
            let _ = out
                .send(TrayEvent::Ready {
                    available: initial_available,
                    updater: Some(TrayUpdateSender { tx: snap_tx }),
                })
                .await;

            // Emit D-Bus tooltip and menu layout signals whenever the snapshot changes.
            let snap_conn = conn.clone();
            let snap_shared = Arc::clone(&shared);
            let snap_task = tokio::spawn(async move {
                while snap_rx.changed().await.is_ok() {
                    let next_snap = snap_rx.borrow().clone();
                    let rev = if let Ok(mut g) = snap_shared.lock() {
                        g.snapshot = next_snap;
                        g.revision = g.revision.saturating_add(1);
                        g.revision
                    } else {
                        continue;
                    };
                    if let Ok(sni_ref) = snap_conn
                        .object_server()
                        .interface::<_, StatusNotifierItem>(SNI_OBJ_PATH)
                        .await
                    {
                        let _ = StatusNotifierItem::new_tool_tip(sni_ref.signal_emitter()).await;
                    }
                    if let Ok(menu_ref) = snap_conn
                        .object_server()
                        .interface::<_, DBusMenu>(MENU_OBJ_PATH)
                        .await
                    {
                        let _ =
                            DBusMenu::layout_updated(menu_ref.signal_emitter(), rev, MENU_ID_ROOT)
                                .await;
                    }
                }
            });

            // Detect StatusNotifierWatcher restarts (e.g. Quickshell/Waybar reload) and re-register automatically.
            let watcher_conn = conn.clone();
            let watcher_out = out.clone();
            let watcher_task = tokio::spawn(async move {
                let Ok(dbus_proxy) = zbus::fdo::DBusProxy::new(&watcher_conn).await else {
                    return;
                };
                let Ok(mut owner_changes) = dbus_proxy.receive_name_owner_changed().await else {
                    return;
                };
                let mut watcher_out = watcher_out;
                while let Some(sig) = owner_changes.next().await {
                    if let Ok(args) = sig.args()
                        && args.name().as_str() == WATCHER_BUS_NAME
                    {
                        let available = if args.new_owner().is_some() {
                            register_with_watcher(&watcher_conn, &sni_bus_name).await
                        } else {
                            false
                        };
                        if watcher_out
                            .send(TrayEvent::WatcherAvailabilityChanged(available))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            });

            while let Some(action) = action_rx.recv().await {
                if out.send(TrayEvent::Action(action)).await.is_err() {
                    break;
                }
            }

            snap_task.abort();
            watcher_task.abort();
        },
    )
}
