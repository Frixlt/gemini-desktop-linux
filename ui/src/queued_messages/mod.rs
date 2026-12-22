#![allow(unused_imports)]
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use iced::widget::{button, column, container, row, space, text, text_input, tooltip};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length};

use crate::i18n::t;
use crate::icons::Icon;
use crate::sidebar::group_subagents_into_folders;
use crate::theme::font_medium;
use crate::{App, Message, ghost_btn_style, truncate_single_line};


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;
#[cfg(test)]
mod tests;

pub const NEW_CONV_QUEUE_KEY: &str = "__new__";
pub const SEND_LONG_PRESS_MS: u64 = 380;
#[derive(Debug, Clone)]
pub struct QueuedMessage {
    pub id: u64,
    pub raw_text: String,
    pub reply_quote: Option<String>,
    pub file_paths: Vec<PathBuf>,
    #[allow(dead_code)]
    pub created_at: Instant,
}
#[derive(Debug, Default)]
pub struct QueuedMessagesState {
    pub by_conv: HashMap<String, Vec<QueuedMessage>>,
    pub collapsed: HashSet<String>,
    pub editing: Option<(String, u64, String)>,
    pub next_id: u64,
    pub send_hold_seq: u64,
    pub send_hold_started: Option<Instant>,
    pub send_hold_queued: bool,
    pub send_btn_hovered: bool,
}
impl QueuedMessagesState {
    pub fn enqueue(
        &mut self,
        conv_key: String,
        raw_text: String,
        reply_quote: Option<String>,
        file_paths: Vec<PathBuf>,
    ) -> u64 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let id = self.next_id;
        self.by_conv.entry(conv_key).or_default().push(QueuedMessage {
            id,
            raw_text,
            reply_quote,
            file_paths,
            created_at: Instant::now(),
        });
        id
    }

    pub fn migrate_key(&mut self, from: &str, to: &str) {
        if from == to || to.is_empty() {
            return;
        }
        if let Some(mut items) = self.by_conv.remove(from)
            && !items.is_empty()
        {
            self.by_conv
                .entry(to.to_string())
                .or_default()
                .append(&mut items);
        }
        if self.collapsed.remove(from) {
            self.collapsed.insert(to.to_string());
        }
        if let Some((ref mut edit_key, _, _)) = self.editing
            && edit_key == from
        {
            *edit_key = to.to_string();
        }
    }

    pub fn remove(&mut self, conv_key: &str, id: u64) -> Option<QueuedMessage> {
        if let Some((ref ek, eid, _)) = self.editing
            && ek == conv_key
            && eid == id
        {
            self.editing = None;
        }
        let list = self.by_conv.get_mut(conv_key)?;
        let pos = list.iter().position(|m| m.id == id)?;
        let removed = list.remove(pos);
        if list.is_empty() {
            self.by_conv.remove(conv_key);
            self.collapsed.remove(conv_key);
        }
        Some(removed)
    }

    pub fn pop_first(&mut self, conv_key: &str) -> Option<QueuedMessage> {
        let first_id = self.by_conv.get(conv_key)?.first()?.id;
        self.remove(conv_key, first_id)
    }

    pub fn start_edit(&mut self, conv_key: &str, id: u64) {
        if let Some(item) = self
            .by_conv
            .get(conv_key)
            .and_then(|v| v.iter().find(|m| m.id == id))
        {
            self.editing = Some((conv_key.to_string(), id, item.raw_text.clone()));
            self.collapsed.remove(conv_key);
        }
    }

    pub fn save_edit(&mut self) {
        let Some((conv_key, id, draft)) = self.editing.take() else {
            return;
        };
        let trimmed = draft.trim().to_string();
        if let Some(list) = self.by_conv.get_mut(&conv_key)
            && let Some(item) = list.iter_mut().find(|m| m.id == id)
        {
            if trimmed.is_empty() && item.file_paths.is_empty() && item.reply_quote.is_none() {
                list.retain(|m| m.id != id);
                if list.is_empty() {
                    self.by_conv.remove(&conv_key);
                    self.collapsed.remove(&conv_key);
                }
            } else {
                item.raw_text = trimmed;
            }
        }
    }

    pub fn cancel_edit(&mut self) {
        self.editing = None;
    }

    pub fn clear_conv(&mut self, conv_key: &str) {
        self.by_conv.remove(conv_key);
        self.collapsed.remove(conv_key);
        if self.editing.as_ref().is_some_and(|(k, _, _)| k == conv_key) {
            self.editing = None;
        }
    }

    pub fn toggle_collapsed(&mut self, conv_key: &str) {
        if !self.collapsed.remove(conv_key) {
            self.collapsed.insert(conv_key.to_string());
        }
    }

    pub fn items(&self, conv_key: &str) -> &[QueuedMessage] {
        self.by_conv
            .get(conv_key)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    #[cfg(test)]
    pub fn format_payload(msg: &QueuedMessage) -> (String, Vec<PathBuf>) {
        let prompt = if let Some(ref q) = msg.reply_quote {
            let quoted = q
                .lines()
                .map(|l| format!("> {l}"))
                .collect::<Vec<_>>()
                .join("\n");
            if msg.raw_text.is_empty() {
                quoted
            } else {
                format!("{quoted}\n\n{}", msg.raw_text)
            }
        } else {
            msg.raw_text.clone()
        };
        (prompt, msg.file_paths.clone())
    }
}
