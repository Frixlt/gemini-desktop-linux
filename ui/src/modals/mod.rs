#![allow(unused_imports)]
use crate::i18n::{LanguagePref, Locale, t};
use crate::icons::Icon;
use crate::ipc::{ConversationSummary, RegisteredDevice};
use crate::markdown_view;
use crate::theme::{AppTheme, ThemeMode, font_medium, font_regular, font_semibold};
use crate::{
    App, CanvasPreviewState, Message, SEARCH_INPUT_ID, chunk_elements, format_reset_time,
    ghost_btn_style, is_html_artifact, truncate_single_line,
};
use iced::widget::{
    button, column, container, image, mouse_area, row, scrollable, space, stack, text, text_input,
};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Fill, Length, Padding, Shadow,
    Vector,
};


mod accounts_browser;
mod canvas_preview;
mod debug_image;
mod proxy;
mod search;
mod settings;
mod settings_prefs;
mod settings_remote;
mod settings_remote_mcp;
mod settings_usage;
mod skills_import;
mod tos;
