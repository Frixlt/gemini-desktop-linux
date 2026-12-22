#![allow(unused_imports)]
use super::*;
use iced::border;
use iced::font::{Family, Weight};
use iced::theme::Palette;
use iced::widget::{markdown, scrollable};
use iced::{Background, Border, Color, Font, Padding, Theme};
use std::collections::HashMap;
use std::path::PathBuf;


impl AppTheme {
    /// Minimal scrollbar style with a transparent track and thin rounded hover scroller.
    pub fn subtle_scrollable_style_with_fg(
        fg: Color,
        status: scrollable::Status,
    ) -> scrollable::Style {
        let alpha = match status {
            scrollable::Status::Active { .. } => 0.0,
            scrollable::Status::Hovered {
                is_vertical_scrollbar_hovered,
                is_horizontal_scrollbar_hovered,
                ..
            } => {
                if is_vertical_scrollbar_hovered || is_horizontal_scrollbar_hovered {
                    0.30
                } else {
                    0.14
                }
            }
            scrollable::Status::Dragged { .. } => 0.40,
        };

        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                background: Background::Color(Color::from_rgba(fg.r, fg.g, fg.b, alpha)),
                border: Border {
                    radius: 4.0.into(),
                    width: 0.0,
                    color: Color::TRANSPARENT,
                },
            },
        };

        scrollable::Style {
            container: iced::widget::container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            auto_scroll: scrollable::AutoScroll {
                background: Background::Color(Color::TRANSPARENT),
                border: Border::default(),
                shadow: iced::Shadow::default(),
                icon: Color::TRANSPARENT,
            },
        }
    }
    /// Horizontal scrollbar style for code blocks and wide tables.
    /// Keeps a subtle thumb visible even without hover so users can tell lines are horizontally scrollable.
    pub fn overflow_scrollable_style_with_fg(
        fg: Color,
        status: scrollable::Status,
    ) -> scrollable::Style {
        let alpha = match status {
            scrollable::Status::Active { .. } => 0.20,
            scrollable::Status::Hovered {
                is_vertical_scrollbar_hovered,
                is_horizontal_scrollbar_hovered,
                ..
            } => {
                if is_vertical_scrollbar_hovered || is_horizontal_scrollbar_hovered {
                    0.46
                } else {
                    0.30
                }
            }
            scrollable::Status::Dragged { .. } => 0.58,
        };
        let mut style = Self::subtle_scrollable_style_with_fg(fg, status);
        let scroller = Background::Color(Color::from_rgba(fg.r, fg.g, fg.b, alpha));
        style.vertical_rail.scroller.background = scroller;
        style.horizontal_rail.scroller.background = scroller;
        style
    }
    pub fn markdown_settings(&self) -> markdown::Settings {
        let link_color = if self.is_dark {
            self.accent
        } else {
            mix(self.accent, self.text_primary, 0.14)
        };
        let style = markdown::Style {
            font: font_regular(),
            inline_code_highlight: markdown::Highlight {
                background: self.bg_inline_code.into(),
                border: border::rounded(4),
            },
            inline_code_padding: Padding {
                top: 0.0,
                right: 1.5,
                bottom: 0.0,
                left: 1.5,
            },
            inline_code_color: self.text_inline_code,
            inline_code_font: Font::MONOSPACE,
            code_block_font: Font::MONOSPACE,
            link_color,
        };
        let mut settings = markdown::Settings::with_text_size(15.0, style);
        settings.h1_size = 22.0.into();
        settings.h2_size = 19.0.into();
        settings.h3_size = 16.5.into();
        settings.h4_size = 15.5.into();
        settings.h5_size = 14.5.into();
        settings.h6_size = 14.0.into();
        settings.code_size = 13.0.into();
        settings.spacing = 14.0.into();
        settings
    }

    /// Compact markdown typography for narrow side panels such as the Swarm Board.
    pub fn markdown_settings_compact(&self) -> markdown::Settings {
        let mut settings = self.markdown_settings();
        settings.text_size = 12.0.into();
        settings.h1_size = 15.5.into();
        settings.h2_size = 14.5.into();
        settings.h3_size = 13.5.into();
        settings.h4_size = 12.5.into();
        settings.h5_size = 12.0.into();
        settings.h6_size = 11.5.into();
        settings.code_size = 11.0.into();
        settings.spacing = 6.0.into();
        settings
    }
}
pub(super) fn omarchy_current_dir() -> Option<PathBuf> {
    if let Ok(state_home) = std::env::var("XDG_STATE_HOME")
        && !state_home.is_empty()
    {
        let p = PathBuf::from(state_home).join("omarchy").join("current");
        if p.exists() {
            return Some(p);
        }
    }
    let home = std::env::var("HOME").ok()?;
    let p = PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("omarchy")
        .join("current");
    if p.exists() { Some(p) } else { None }
}
/// Parses simple `key = "value"` TOML entries, preserving `#` hex color codes inside quotes.
pub(super) fn parse_simple_toml(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim().to_string();
        let v = v.trim();
        let val = if let Some(rest) = v.strip_prefix('"') {
            rest.split('"').next().unwrap_or("").to_string()
        } else if let Some(rest) = v.strip_prefix('\'') {
            rest.split('\'').next().unwrap_or("").to_string()
        } else {
            v.split('#').next().unwrap_or("").trim().to_string()
        };
        if !key.is_empty() && !val.is_empty() {
            map.insert(key, val);
        }
    }
    map
}
pub(super) fn parse_hex(s: &str) -> Option<Color> {
    let clean = s.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(clean, 16).ok()?;
    Some(hex(v))
}
pub(super) fn hex(v: u32) -> Color {
    let r = ((v >> 16) & 0xff) as f32 / 255.0;
    let g = ((v >> 8) & 0xff) as f32 / 255.0;
    let b = (v & 0xff) as f32 / 255.0;
    Color::from_rgb(r, g, b)
}
pub(crate) fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::from_rgba(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}
pub(super) fn luminance(c: Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}
/// Returns hue angle (0..360 deg) and saturation (0..1), or `None` for achromatic colors.
pub(super) fn hue_saturation(c: Color) -> Option<(f32, f32)> {
    let max = c.r.max(c.g).max(c.b);
    let min = c.r.min(c.g).min(c.b);
    let delta = max - min;
    if delta < 1e-4 {
        return None;
    }
    let hue = if max == c.r {
        60.0 * ((c.g - c.b) / delta).rem_euclid(6.0)
    } else if max == c.g {
        60.0 * ((c.b - c.r) / delta + 2.0)
    } else {
        60.0 * ((c.r - c.g) / delta + 4.0)
    };
    Some((hue, delta / max))
}
/// Returns whether `c` is sufficiently saturated and lies in the clockwise hue arc `from`..`to` (wrapping past 0° allowed).
pub(super) fn hue_within(c: Color, from: f32, to: f32) -> bool {
    let Some((hue, saturation)) = hue_saturation(c) else {
        return false;
    };
    if saturation < 0.2 {
        return false;
    }
    if from <= to {
        (from..=to).contains(&hue)
    } else {
        hue >= from || hue <= to
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    pub(super) fn omarchy_lupine_colors_toml_parses_hex_correctly() {
        let sample = r##"
mode = "light"
accent = "#3264eb" # inline comment
background = "#fafafa"
dark_background = "#ececec"
foreground = "#212121"
"##;
        let theme = AppTheme::from_omarchy_toml(sample, "lupine", "gen1".into())
            .expect("Omarchy TOML should parse successfully");
        assert!(!theme.is_dark);
        assert_eq!(theme.theme_name, "lupine · Light");
        // In light mode, the sidebar should be brighter (closer to white) than the canvas.
        assert!(luminance(theme.bg_sidebar) > luminance(theme.bg_canvas));
        assert_eq!(theme.accent, hex(0x3264eb));
        assert_eq!(theme.text_primary, hex(0x212121));
        // In light themes, the code surface should be light with dark text.
        assert!(luminance(theme.bg_code) > 0.85);
        assert!(luminance(theme.bg_code) < luminance(theme.bg_canvas));
        assert!(luminance(theme.bg_code_header) < luminance(theme.bg_code));
        assert!(luminance(theme.bg_code) - luminance(theme.text_code) >= 0.5);
    }

    #[test]
    pub(super) fn non_semantic_ansi_colors_are_not_used_for_status_tokens() {
        // In themes like lupine where red=magenta, orange/yellow=blue, and green=purple,
        // danger/warning/success lose their semantic meaning and must fall back to official Gemini colors.
        let lupine = r##"
mode = "light"
accent = "#3264eb"
background = "#fafafa"
foreground = "#212121"
red = "#c900c4"
yellow = "#026fde"
orange = "#026fde"
green = "#4a2fd0"
"##;
        let theme = AppTheme::from_omarchy_toml(lupine, "lupine", "g".into()).unwrap();
        assert_eq!(theme.danger, hex(0xd93025));
        assert_eq!(theme.warning, hex(0xe37400));
        assert_eq!(theme.success, hex(0x188038));

        // Preserve theme colors whose semantic hue matches (Catppuccin, Nord, Tokyo Night, Rosé Pine).
        for (red, orange, green) in [
            (0xf38ba8, 0xfab387, 0xa6e3a1),
            (0xbf616a, 0xd08770, 0xa3be8c),
            (0xf7768e, 0xff9e64, 0x9ece6a),
            (0xeb6f92, 0xf6c177, 0x9ccfd8),
        ] {
            let toml = format!(
                "mode = \"dark\"\nbackground = \"#1e1e2e\"\nred = \"#{red:06x}\"\norange = \"#{orange:06x}\"\ngreen = \"#{green:06x}\"\n"
            );
            let theme = AppTheme::from_omarchy_toml(&toml, "t", "g".into()).unwrap();
            assert_eq!(theme.danger, hex(red), "red #{red:06x}");
            assert_eq!(theme.warning, hex(orange), "orange #{orange:06x}");
            if green == 0x9ccfd8 {
                // Rosé Pine's foam is cyan, so do not use it as the success color.
                assert_eq!(theme.success, hex(0x81c995));
            } else {
                assert_eq!(theme.success, hex(green), "green #{green:06x}");
            }
        }
    }

    #[test]
    pub(super) fn code_view_text_contrast_is_sufficient_in_light_and_dark() {
        for is_dark in [false, true] {
            let theme = AppTheme::fallback(is_dark);
            assert_eq!(luminance(theme.bg_code) < 0.5, is_dark);
            let contrast = (luminance(theme.text_code) - luminance(theme.bg_code)).abs();
            assert!(
                contrast >= 0.5,
                "is_dark={is_dark}: insufficient code view luminance contrast ({contrast:.2})"
            );
        }
    }
}
