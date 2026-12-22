#![allow(unused_imports)]
use crate::app::*;
use crate::i18n::Locale;
use crate::ipc::*;
use crate::theme::{AppTheme, ThemeMode};
use crate::*;
use iced::widget::{image, text_editor};
use iced::{Event, keyboard, mouse};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(super) fn dummy_chunk(delta: &str, text: &str) -> ChatStreamChunk {
    ChatStreamChunk {
        kind: String::new(),
        conversation_id: String::new(),
        request_id: String::new(),
        response_id: String::new(),
        text: text.to_string(),
        delta: delta.to_string(),
        thoughts: String::new(),
        thoughts_delta: String::new(),
        status_text: String::new(),
        tool_activities: Vec::new(),
        artifacts: Vec::new(),
        follow_up: None,
        elicitations: None,
        confirmation_request: None,
        target_device_name: String::new(),
        title: String::new(),
        model: String::new(),
        model_display_name: String::new(),
        memory_saved: false,
        segment_breaks: Vec::new(),
        collapsed_browsers: Vec::new(),
        model_files: Vec::new(),
        done: false,
    }
}

mod part_1;
mod part_2;
mod part_3;
mod part_4;
mod part_5;
mod part_6;
mod selection_ask_tests;
