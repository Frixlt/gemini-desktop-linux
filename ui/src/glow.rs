use iced::mouse;
use iced::widget::canvas::{self, Fill, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

/// Centered radial blue glow backdrop matching the original Gemini desktop welcome screen.
/// To prevent white clipping caused by low-alpha accumulation on some GPU pipelines,
/// stacks opaque elliptical layers interpolated with Gaussian falloff from `bg` to `color`, outer to inner.
/// Uses `canvas::Cache` to reuse geometry on frames where size, theme, and mode are unchanged.
pub struct WelcomeGlow<'a> {
    pub cache: &'a canvas::Cache,
    pub bg: Color,
    pub color: Color,
    pub is_dark: bool,
}

impl<Message> canvas::Program<Message> for WelcomeGlow<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let geom = self.cache.draw(renderer, bounds.size(), |frame| {
            // Fill the background in the same shader colorspace first to avoid a gamma seam ring between container and canvas.
            frame.fill_rectangle(Point::ORIGIN, bounds.size(), self.bg);

            let cx = bounds.width * 0.5;
            // Position the center directly behind the composer and [Chat|Tasks] toggle, matching the original app.
            let cy = bounds.height * 0.525;
            let max_rx = (bounds.width * 0.50).clamp(300.0, 540.0);
            let max_ry = (bounds.height * 0.40).clamp(260.0, 460.0);

            let steps = 52usize;
            let peak_strength = if self.is_dark { 0.17 } else { 0.42 };
            let k = 4.0_f32;
            let edge_exp = (-k).exp();
            let norm = 1.0 - edge_exp;

            for i in (1..steps).rev() {
                let t = i as f32 / steps as f32;
                let rx = max_rx * t;
                let ry = max_ry * t;
                let g = (((-k * t * t).exp() - edge_exp) / norm).clamp(0.0, 1.0);
                let strength = peak_strength * g;
                let col = blend_opaque(self.bg, self.color, strength);

                let ellipse = ellipse_path(cx, cy, rx, ry);
                frame.fill(&ellipse, col);
            }
        });

        vec![geom]
    }
}

fn blend_opaque(bg: Color, fg: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::from_rgb(
        bg.r + (fg.r - bg.r) * t,
        bg.g + (fg.g - bg.g) * t,
        bg.b + (fg.b - bg.b) * t,
    )
}

/// Builds a smooth mathematical ellipse path using 4 cubic Bezier curves.
fn ellipse_path(cx: f32, cy: f32, rx: f32, ry: f32) -> Path {
    const KAPPA: f32 = 0.552_284_8;
    let ox = rx * KAPPA;
    let oy = ry * KAPPA;
    Path::new(|b| {
        b.move_to(Point::new(cx, cy - ry));
        b.bezier_curve_to(
            Point::new(cx + ox, cy - ry),
            Point::new(cx + rx, cy - oy),
            Point::new(cx + rx, cy),
        );
        b.bezier_curve_to(
            Point::new(cx + rx, cy + oy),
            Point::new(cx + ox, cy + ry),
            Point::new(cx, cy + ry),
        );
        b.bezier_curve_to(
            Point::new(cx - ox, cy + ry),
            Point::new(cx - rx, cy + oy),
            Point::new(cx - rx, cy),
        );
        b.bezier_curve_to(
            Point::new(cx - rx, cy - oy),
            Point::new(cx - ox, cy - ry),
            Point::new(cx, cy - ry),
        );
        b.close();
    })
}

/// Masks the four corners of a square profile image with the background color to form a circular avatar.
pub struct AvatarCircleMask<'a> {
    pub cache: &'a canvas::Cache,
    pub bg: Color,
}

impl<Message> canvas::Program<Message> for AvatarCircleMask<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let geom = self.cache.draw(renderer, bounds.size(), |frame| {
            let w = bounds.width;
            let h = bounds.height;
            // Expand the mask outer edge by 1px and inset the circle radius by 1.5px so square image corners
            // never bleed through by 1px under fractional scaling (1.25x/1.5x).
            let r = (w.min(h) * 0.5 - 1.5).max(1.0);

            let mask = Path::new(|b| {
                b.rectangle(Point::new(-1.0, -1.0), Size::new(w + 2.0, h + 2.0));
                b.circle(Point::new(w * 0.5, h * 0.5), r);
            });
            frame.fill(
                &mask,
                Fill {
                    style: canvas::Style::Solid(self.bg),
                    rule: canvas::fill::Rule::EvenOdd,
                },
            );
        });
        vec![geom]
    }
}

/// Split-ring usage limits widget (Codex style):
/// - Top arc: 5-hour session limit (remaining ratio 1.0..=0.0; red when exhausted).
/// - Bottom arc: weekly limit (remaining ratio 1.0..=0.0; '!' in center when exhausted).
pub struct UsageLimitsRing<'a> {
    pub cache: &'a canvas::Cache,
    pub five_hour_remaining: f32,
    pub five_hour_exhausted: bool,
    pub weekly_remaining: f32,
    pub weekly_exhausted: bool,
    pub has_data: bool,
    pub fill_color: Color,
    pub track_color: Color,
    pub danger_color: Color,
}

fn arc_polyline(cx: f32, cy: f32, r: f32, start_rad: f32, end_rad: f32, segments: usize) -> Path {
    let steps = segments.max(2);
    Path::new(|b| {
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let a = start_rad + (end_rad - start_rad) * t;
            let pt = Point::new(cx + r * a.cos(), cy + r * a.sin());
            if i == 0 {
                b.move_to(pt);
            } else {
                b.line_to(pt);
            }
        }
    })
}

impl<Message> canvas::Program<Message> for UsageLimitsRing<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let geom = self.cache.draw(renderer, bounds.size(), |frame| {
            let cx = bounds.width * 0.5;
            let cy = bounds.height * 0.5;
            let r = (bounds.width.min(bounds.height) * 0.5 - 2.2).max(5.0);
            let stroke_w = 2.2_f32;
            let gap = 0.24_f32; // ~14 deg gap on left and right between top and bottom halves
            let span = std::f32::consts::PI - 2.0 * gap;

            let make_stroke = |color: Color| Stroke {
                style: canvas::Style::Solid(color),
                width: stroke_w,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };

            // Top half-arc (5-hour limit): left -> top -> right (PI + gap .. 2*PI - gap)
            let top_start = std::f32::consts::PI + gap;
            let top_end = std::f32::consts::TAU - gap;
            frame.stroke(
                &arc_polyline(cx, cy, r, top_start, top_end, 28),
                make_stroke(self.track_color),
            );
            if self.has_data {
                if self.five_hour_exhausted {
                    frame.stroke(
                        &arc_polyline(cx, cy, r, top_start, top_end, 28),
                        make_stroke(self.danger_color),
                    );
                } else {
                    let rem = self.five_hour_remaining.clamp(0.0, 1.0);
                    if rem > 0.005 {
                        frame.stroke(
                            &arc_polyline(cx, cy, r, top_start, top_start + span * rem, 28),
                            make_stroke(self.fill_color),
                        );
                    }
                }
            }

            // Bottom half-arc (weekly limit): left -> bottom -> right (PI - gap .. gap)
            let bot_start = std::f32::consts::PI - gap;
            let bot_end = gap;
            frame.stroke(
                &arc_polyline(cx, cy, r, bot_start, bot_end, 28),
                make_stroke(self.track_color),
            );
            if self.has_data {
                if self.weekly_exhausted {
                    frame.stroke(
                        &arc_polyline(cx, cy, r, bot_start, bot_end, 28),
                        make_stroke(self.danger_color),
                    );
                } else {
                    let rem = self.weekly_remaining.clamp(0.0, 1.0);
                    if rem > 0.005 {
                        frame.stroke(
                            &arc_polyline(cx, cy, r, bot_start, bot_start - span * rem, 28),
                            make_stroke(self.fill_color),
                        );
                    }
                }
            }

            // Center exclamation mark only when weekly limit is exhausted
            if self.has_data && self.weekly_exhausted {
                let stem = Path::new(|b| {
                    b.move_to(Point::new(cx, cy - 4.1));
                    b.line_to(Point::new(cx, cy + 0.9));
                });
                frame.stroke(
                    &stem,
                    Stroke {
                        style: canvas::Style::Solid(self.fill_color),
                        width: 1.8,
                        line_cap: LineCap::Round,
                        ..Stroke::default()
                    },
                );
                let dot = Path::circle(Point::new(cx, cy + 3.7), 1.05);
                frame.fill(&dot, self.fill_color);
            }
        });
        vec![geom]
    }
}
