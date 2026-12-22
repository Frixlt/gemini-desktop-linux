#![allow(unused_imports)]
use iced::border;
use iced::font::{Family, Weight};
use iced::theme::Palette;
use iced::widget::{markdown, scrollable};
use iced::{Background, Border, Color, Font, Padding, Theme};
use std::collections::HashMap;
use std::path::PathBuf;


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;
mod part_3;
#[allow(unused_imports)]
pub use part_3::*;

pub fn font_regular() -> Font {
    Font::with_name("Noto Sans CJK KR")
}
pub fn font_medium() -> Font {
    Font {
        family: Family::Name("Noto Sans CJK KR"),
        weight: Weight::Medium,
        ..Font::DEFAULT
    }
}
pub fn font_semibold() -> Font {
    Font {
        family: Family::Name("Noto Sans CJK KR"),
        weight: Weight::Semibold,
        ..Font::DEFAULT
    }
}
pub fn font_bold() -> Font {
    Font {
        family: Family::Name("Noto Sans CJK KR"),
        weight: Weight::Bold,
        ..Font::DEFAULT
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}
impl ThemeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    pub fn label_for(self, locale: crate::i18n::Locale) -> &'static str {
        crate::i18n::t(locale, self.label())
    }
}
/// Semantic color tokens derived from the system theme (Omarchy `colors.toml` or XDG dark/light mode).
/// Matching the original Gemini desktop app, light mode uses a clean sidebar with a softly blue-tinted canvas and centered glow.
#[derive(Debug, Clone, PartialEq)]
pub struct AppTheme {
    pub is_dark: bool,
    pub theme_name: String,
    pub generation: String,

    pub bg_canvas: Color,
    pub bg_sidebar: Color,
    pub bg_composer: Color,
    pub bg_popover: Color,
    pub bg_user_bubble: Color,
    pub bg_hover: Color,
    pub bg_active: Color,
    pub bg_nav_active: Color,
    pub bg_thought: Color,
    pub bg_chip: Color,
    pub bg_segment: Color,
    pub bg_code: Color,
    pub bg_code_header: Color,
    pub bg_inline_code: Color,
    pub glow_color: Color,
    pub glow_task_color: Color,

    pub border: Color,
    pub border_subtle: Color,

    pub text_primary: Color,
    pub text_strong: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub text_inline_code: Color,
    pub text_code: Color,

    pub accent: Color,
    pub accent_fg: Color,
    pub accent_soft: Color,
    pub danger: Color,
    pub warning: Color,
    pub success: Color,
}
