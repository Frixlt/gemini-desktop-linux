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
    /// Loads the palette according to the user theme mode (`system`/`light`/`dark`).
    pub fn load_with_mode(mode: ThemeMode, fallback_dark: bool) -> Self {
        match mode {
            ThemeMode::System => Self::load(fallback_dark),
            ThemeMode::Light => {
                let mut t = Self::fallback(false);
                t.theme_name = "Light (Manual)".into();
                t
            }
            ThemeMode::Dark => {
                let mut t = Self::fallback(true);
                t.theme_name = "Dark (Manual)".into();
                t
            }
        }
    }
    /// Prefers the Omarchy system theme, falling back to the built-in dark/light palette if unavailable.
    pub fn load(fallback_dark: bool) -> Self {
        if let Some(omarchy) = Self::load_omarchy() {
            return omarchy;
        }
        Self::fallback(fallback_dark)
    }
    /// Returns the localized display name for the active theme.
    pub fn display_name(&self, locale: crate::i18n::Locale) -> String {
        crate::i18n::localize_theme_name(locale, &self.theme_name)
    }
    /// Quickly reads only the Omarchy `theme.generation` value to detect theme changes.
    pub fn current_omarchy_generation() -> Option<String> {
        let dir = omarchy_current_dir()?;
        if let Ok(generation) = std::fs::read_to_string(dir.join("theme.generation")) {
            let trimmed = generation.trim().to_string();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
        let meta = std::fs::metadata(dir.join("theme").join("colors.toml")).ok()?;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        Some(format!("{}-{}", meta.len(), mtime))
    }
    pub(super) fn load_omarchy() -> Option<Self> {
        let dir = omarchy_current_dir()?;
        let colors_path = dir.join("theme").join("colors.toml");
        let raw = std::fs::read_to_string(colors_path).ok()?;
        let generation = Self::current_omarchy_generation().unwrap_or_default();
        let name = std::fs::read_to_string(dir.join("theme.name"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "omarchy".into());
        Self::from_omarchy_toml(&raw, &name, generation)
    }
    pub fn from_omarchy_toml(raw: &str, name: &str, generation: String) -> Option<Self> {
        let kv = parse_simple_toml(raw);

        let background = parse_hex(kv.get("background")?)?;
        let is_dark = match kv.get("mode").map(|s| s.as_str()) {
            Some("light") => false,
            Some("dark") => true,
            _ => luminance(background) < 0.5,
        };

        let foreground = kv
            .get("foreground")
            .and_then(|s| parse_hex(s))
            .unwrap_or_else(|| if is_dark { hex(0xe3e3e3) } else { hex(0x1f1f1f) });
        let bright_fg = kv
            .get("bright_foreground")
            .and_then(|s| parse_hex(s))
            .unwrap_or(foreground);
        let dark_fg = kv
            .get("dark_foreground")
            .and_then(|s| parse_hex(s))
            .unwrap_or_else(|| mix(foreground, background, 0.44));

        let dark_bg = kv
            .get("dark_background")
            .and_then(|s| parse_hex(s))
            .unwrap_or_else(|| {
                if is_dark {
                    mix(background, Color::BLACK, 0.25)
                } else {
                    mix(background, Color::BLACK, 0.05)
                }
            });
        let darker_bg = kv
            .get("darker_background")
            .and_then(|s| parse_hex(s))
            .unwrap_or_else(|| mix(dark_bg, Color::BLACK, 0.20));
        let lighter_bg = kv
            .get("lighter_background")
            .and_then(|s| parse_hex(s))
            .unwrap_or_else(|| {
                if is_dark {
                    mix(background, Color::WHITE, 0.08)
                } else {
                    mix(background, Color::WHITE, 0.78)
                }
            });

        let accent = kv
            .get("accent")
            .or_else(|| kv.get("blue"))
            .and_then(|s| parse_hex(s))
            .unwrap_or_else(|| if is_dark { hex(0x8ab4f8) } else { hex(0x1a73e8) });

        // ANSI color names in a theme do not guarantee semantic meaning (e.g. lupine has red=magenta, green=purple).
        // Only use them when their hue actually matches the intended meaning; otherwise fall back to official Gemini status colors.
        let danger = kv
            .get("red")
            .and_then(|s| parse_hex(s))
            .filter(|c| hue_within(*c, 330.0, 25.0))
            .unwrap_or_else(|| if is_dark { hex(0xf28b82) } else { hex(0xd93025) });
        let warning = ["orange", "yellow"]
            .iter()
            .filter_map(|key| kv.get(*key).and_then(|s| parse_hex(s)))
            .find(|c| hue_within(*c, 12.0, 70.0))
            .unwrap_or_else(|| if is_dark { hex(0xfdd663) } else { hex(0xe37400) });
        let success = kv
            .get("green")
            .and_then(|s| parse_hex(s))
            .filter(|c| hue_within(*c, 65.0, 170.0))
            .unwrap_or_else(|| if is_dark { hex(0x81c995) } else { hex(0x188038) });

        // Original Gemini desktop tone reference:
        // Light mode pairs a pure white sidebar (#FFFFFF) with a clean off-white canvas (#FAFAFA family) and a pastel blue center glow.
        // Dark mode uses a sidebar surface one step deeper than the canvas.
        let (bg_sidebar, bg_canvas) = if is_dark {
            (dark_bg, background)
        } else {
            (Color::WHITE, background)
        };

        let bg_composer = if is_dark {
            lighter_bg
        } else {
            Color::WHITE
        };
        let bg_popover = if is_dark {
            mix(lighter_bg, Color::WHITE, 0.05)
        } else {
            Color::WHITE
        };
        let bg_user_bubble = if is_dark {
            mix(lighter_bg, accent, 0.14)
        } else {
            mix(bg_canvas, accent, 0.09)
        };
        let bg_hover = if is_dark {
            mix(bg_sidebar, foreground, 0.08)
        } else {
            mix(bg_sidebar, foreground, 0.05)
        };
        let bg_nav_active = if is_dark {
            mix(bg_sidebar, foreground, 0.11)
        } else {
            mix(bg_sidebar, foreground, 0.065)
        };
        let bg_active = if is_dark {
            mix(bg_sidebar, accent, 0.24)
        } else {
            mix(bg_sidebar, accent, 0.13)
        };
        let bg_thought = if is_dark {
            mix(bg_canvas, lighter_bg, 0.65)
        } else {
            mix(bg_canvas, dark_bg, 0.50)
        };
        let bg_chip = if is_dark {
            lighter_bg
        } else {
            mix(bg_canvas, foreground, 0.045)
        };
        let bg_segment = if is_dark {
            Color::from_rgba(1.0, 1.0, 1.0, 0.08)
        } else {
            Color::from_rgba(0.16, 0.36, 0.68, 0.085)
        };

        let glow_color = if is_dark {
            mix(accent, hex(0x4a7de0), 0.40)
        } else {
            mix(accent, hex(0x8ec5fc), 0.72)
        };
        let glow_task_color = if is_dark {
            hex(0x6c5ce7)
        } else {
            hex(0xa29bfe)
        };

        // In light themes, use dark text on a slightly muted light surface below the canvas tone, matching official Gemini.
        let (bg_code, bg_code_header, text_code) = if is_dark {
            (darker_bg, dark_bg, hex(0xdbe5f5))
        } else {
            (
                mix(bg_canvas, foreground, 0.045),
                mix(bg_canvas, foreground, 0.085),
                mix(foreground, Color::BLACK, 0.25),
            )
        };

        let bg_inline_code = if is_dark {
            mix(bg_canvas, foreground, 0.12)
        } else {
            mix(bg_canvas, foreground, 0.07)
        };
        let border = if is_dark {
            mix(bg_canvas, foreground, 0.16)
        } else {
            mix(bg_canvas, foreground, 0.10)
        };
        let border_subtle = if is_dark {
            mix(bg_canvas, foreground, 0.09)
        } else {
            mix(bg_canvas, foreground, 0.06)
        };

        let accent_fg = if luminance(accent) > 0.55 {
            hex(0x111111)
        } else {
            Color::WHITE
        };
        let accent_soft = if is_dark {
            mix(bg_canvas, accent, 0.22)
        } else {
            mix(bg_canvas, accent, 0.12)
        };

        Some(Self {
            is_dark,
            theme_name: format!("{name} · {}", if is_dark { "Dark" } else { "Light" }),
            generation,
            bg_canvas,
            bg_sidebar,
            bg_composer,
            bg_popover,
            bg_user_bubble,
            bg_hover,
            bg_active,
            bg_nav_active,
            bg_thought,
            bg_chip,
            bg_segment,
            bg_code,
            bg_code_header,
            bg_inline_code,
            glow_color,
            glow_task_color,
            border,
            border_subtle,
            text_primary: foreground,
            text_strong: bright_fg,
            text_secondary: dark_fg,
            text_muted: mix(dark_fg, bg_canvas, 0.22),
            text_inline_code: bright_fg,
            text_code,
            accent,
            accent_fg,
            accent_soft,
            danger,
            warning,
            success,
        })
    }
    /// Official Gemini light/dark fallback palettes for non-Omarchy environments.
    pub fn fallback(is_dark: bool) -> Self {
        if is_dark {
            let bg = hex(0x131314);
            let surface = hex(0x1b1c1f);
            let accent = hex(0x8ab4f8);
            Self {
                is_dark: true,
                theme_name: "System · Dark".into(),
                generation: String::new(),
                bg_canvas: bg,
                bg_sidebar: hex(0x18191c),
                bg_composer: hex(0x212327),
                bg_popover: hex(0x282a2e),
                bg_user_bubble: hex(0x282a2e),
                bg_hover: hex(0x27292e),
                bg_active: hex(0x1e334f),
                bg_nav_active: hex(0x2a2c32),
                bg_thought: surface,
                bg_chip: hex(0x24262b),
                bg_segment: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                bg_code: hex(0x16171a),
                bg_code_header: hex(0x222429),
                bg_inline_code: hex(0x282a2c),
                glow_color: hex(0x5d92f2),
                glow_task_color: hex(0x6c5ce7),
                border: hex(0x3a3d42),
                border_subtle: hex(0x2a2c30),
                text_primary: hex(0xe3e3e3),
                text_strong: hex(0xf8f9fa),
                text_secondary: hex(0x9aa0a6),
                text_muted: hex(0x7c8087),
                text_inline_code: hex(0xe8eaed),
                text_code: hex(0xdbe5f5),
                accent,
                accent_fg: hex(0x062e6f),
                accent_soft: hex(0x1e2c44),
                danger: hex(0xf28b82),
                warning: hex(0xfdd663),
                success: hex(0x81c995),
            }
        } else {
            let accent = hex(0x1a73e8);
            Self {
                is_dark: false,
                theme_name: "System · Light".into(),
                generation: String::new(),
                bg_canvas: hex(0xfaf9f9),
                bg_sidebar: hex(0xffffff),
                bg_composer: hex(0xffffff),
                bg_popover: hex(0xffffff),
                bg_user_bubble: hex(0xe9eef6),
                bg_hover: hex(0xf2f4f8),
                bg_active: hex(0xe8f0fe),
                bg_nav_active: hex(0xf0f2f5),
                bg_thought: hex(0xf0f3f8),
                bg_chip: hex(0xf1f3f7),
                bg_segment: Color::from_rgba(0.16, 0.36, 0.68, 0.085),
                bg_code: hex(0xf0f4f9),
                bg_code_header: hex(0xe6ebf2),
                bg_inline_code: hex(0xeef1f5),
                glow_color: hex(0x82bcfc),
                glow_task_color: hex(0xa29bfe),
                border: hex(0xe1e5ec),
                border_subtle: hex(0xedf0f5),
                text_primary: hex(0x1f1f1f),
                text_strong: hex(0x111111),
                text_secondary: hex(0x5f6368),
                text_muted: hex(0x80868b),
                text_inline_code: hex(0x1f1f1f),
                text_code: hex(0x1f1f1f),
                accent,
                accent_fg: Color::WHITE,
                accent_soft: hex(0xe8f0fe),
                danger: hex(0xd93025),
                warning: hex(0xe37400),
                success: hex(0x188038),
            }
        }
    }
    pub fn to_iced_theme(&self) -> Theme {
        Theme::custom(
            self.theme_name.clone(),
            Palette {
                background: self.bg_canvas,
                text: self.text_primary,
                primary: self.accent,
                success: self.success,
                warning: self.warning,
                danger: self.danger,
            },
        )
    }
}
