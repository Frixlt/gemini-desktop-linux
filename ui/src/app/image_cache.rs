#![allow(unused_imports)]
use super::*;
use crate::capture::VoiceRecorder;
use crate::i18n::{LanguagePref, Locale, t};
use crate::ipc::{
    AccountProfileInfo, AccountsListResponse, BardModeOption, BotSummary, BotsResponse,
    BrowserSettingsResponse, ChatStreamChunk, ChatStreamRequest, CollapsedBrowserBlock,
    ConversationSummary, ConversationTurn, DevicesResponse, ElicitationsGroup, FollowUpPrompt,
    GeminiQuotaResult, GeneratedImage, HealthResponse, ImportEntry, LibraryEntry, LibraryResponse,
    ListConversationsResponse, ListSkillsResponse, ListTurnsResponse, ModelsResponse,
    MonothreadConversation, MonothreadTopicCluster, Notebook, NotebooksResponse,
    ProxyConfigResponse, ProxyTestResponse, RecommendedSchedule, RegisteredDevice, RemoteEvent,
    RemoteSkill, RemoteStatusSnapshot, RemoteToolActivity, ResponseSegmentBreak,
    ScheduleRunResult, ScheduledTask, SchedulesResponse, SearchHit, SearchResponse, ShareResponse,
    StreamEvent, ToolConfirmation, TurnArtifact, TurnAttachment, UIPreferences, UsageInfo,
    UserProfile, VegaTaskActionRequest, VegaTaskActionResponse, VegaTaskRun,
};
use crate::theme::{AppTheme, ThemeMode, font_regular};
use crate::{
    capture, chat_notify, chat_view, computer_use, diff_viewer, filepicker, goals_panel, hotkey,
    i18n, icons, inspector_panel, ipc, ipc_inspector, loading, markdown_view, modals, pages,
    popovers, queued_messages, quick, selectable_text, sidebar, theme, tool_inspector, tray,
};
use iced::widget::{
    button, canvas, container, image, markdown, mouse_area, operation, row, space, stack,
    text_editor,
};
use iced::{
    Background, Border, Color, Element, Event, Fill, Length, Size, Subscription, Task, Theme,
    clipboard, event, keyboard, mouse, system, task, time, window,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

impl App {
    pub(crate) fn active_chat_image_keys(&self) -> HashSet<String> {
        let mut keys = HashSet::new();
        for msg in &self.messages {
            for att in &msg.attachment_items {
                if is_attachment_image(att) && !att.url.is_empty() {
                    keys.insert(markdown_view::turn_attachment_cache_key(&att.url));
                }
            }
            for img in &msg.generated_images {
                if !img.url.is_empty() {
                    keys.insert(markdown_view::generated_image_cache_key(&img.url));
                }
            }
            for path in msg.markdown.local_image_paths() {
                keys.insert(markdown_view::local_image_cache_key(&path));
            }
        }
        keys
    }

    /// Resolves the original image URL for a cache key from the active conversation, library, or prefixes.
    pub(crate) fn resolve_image_url_for_key(&self, key: &str) -> Option<String> {
        for msg in &self.messages {
            for img in &msg.generated_images {
                if !img.url.is_empty() && markdown_view::generated_image_cache_key(&img.url) == key
                {
                    return Some(img.url.clone());
                }
            }
            for att in &msg.attachment_items {
                if !att.url.is_empty() && markdown_view::turn_attachment_cache_key(&att.url) == key
                {
                    return Some(att.url.clone());
                }
            }
        }
        if let Some(item) = self
            .library_items
            .iter()
            .find(|it| it.id == key && !it.url.is_empty())
        {
            return Some(item.url.clone());
        }
        if let Some(url) = key
            .strip_prefix("gen_img:")
            .or_else(|| key.strip_prefix("turn_att:"))
            && !url.trim().is_empty()
        {
            return Some(url.to_string());
        }
        None
    }

    pub(crate) fn record_failed_image_key(&mut self, key: String) {
        if self.failed_image_keys.contains(&key) {
            if let Some(pos) = self.failed_image_order.iter().position(|k| k == &key) {
                self.failed_image_order.remove(pos);
            }
            self.failed_image_order.push_back(key);
            return;
        }
        self.failed_image_keys.insert(key.clone());
        self.failed_image_order.push_back(key);
        while self.failed_image_order.len() > MAX_FAILED_IMAGE_KEYS {
            if let Some(oldest) = self.failed_image_order.pop_front() {
                self.failed_image_keys.remove(&oldest);
            }
        }
    }

    pub(crate) fn remove_failed_image_key(&mut self, key: &str) {
        if self.failed_image_keys.remove(key)
            && let Some(pos) = self.failed_image_order.iter().position(|k| k == key)
        {
            self.failed_image_order.remove(pos);
        }
    }

    /// Caps the image cache (max 96 entries / 96MiB) using LRU while prioritizing active conversation keys.
    pub(crate) fn cache_library_image(&mut self, key: String, bytes_len: usize, handle: image::Handle) {
        self.cache_library_image_with_limits(
            key,
            bytes_len,
            handle,
            MAX_IMAGE_CACHE_ENTRIES,
            MAX_IMAGE_CACHE_BYTES,
        );
    }

    pub(crate) fn cache_library_image_with_limits(
        &mut self,
        key: String,
        bytes_len: usize,
        handle: image::Handle,
        max_entries: usize,
        max_bytes: usize,
    ) {
        if let Some(pos) = self.library_image_order.iter().position(|k| k == &key) {
            self.library_image_order.remove(pos);
        }
        if let Some(old_size) = self.library_image_sizes.remove(&key) {
            self.library_image_bytes = self.library_image_bytes.saturating_sub(old_size);
        }
        self.library_image_cache.insert(key.clone(), handle);
        self.library_image_sizes.insert(key.clone(), bytes_len);
        self.library_image_bytes = self.library_image_bytes.saturating_add(bytes_len);
        self.library_image_order.push_back(key);

        let needs_eviction = self.library_image_order.len() > max_entries
            || (self.library_image_bytes > max_bytes && self.library_image_order.len() > 1);
        if !needs_eviction {
            return;
        }

        let protected = self.active_chat_image_keys();
        while self.library_image_order.len() > max_entries
            || (self.library_image_bytes > max_bytes && self.library_image_order.len() > 1)
        {
            let searchable = self.library_image_order.len().saturating_sub(1);
            let evict_pos = self
                .library_image_order
                .iter()
                .enumerate()
                .take(searchable)
                .find(|(_, k)| !protected.contains(*k))
                .map(|(i, _)| i)
                .unwrap_or(0);
            if let Some(evicted) = self.library_image_order.remove(evict_pos) {
                self.library_image_cache.remove(&evicted);
                if let Some(sz) = self.library_image_sizes.remove(&evicted) {
                    self.library_image_bytes = self.library_image_bytes.saturating_sub(sz);
                }
            } else {
                break;
            }
        }
    }

    pub(crate) fn flush_dirty_stream_markdown(&mut self) {
        if self.stream_markdown_dirty {
            if let Some(last) = self.messages.last_mut()
                && last.role == Role::Model
            {
                last.markdown = markdown_view::ParsedMarkdown::parse(&last.raw_text);
            }
            self.stream_markdown_dirty = false;
        }
    }

    pub(crate) fn apply_chunk(&mut self, ch: &ChatStreamChunk, is_done: bool) {
        if !ch.conversation_id.is_empty() && !self.temporary_chat {
            self.active_conv_id = Some(ch.conversation_id.clone());
            self.queued
                .migrate_key(queued_messages::NEW_CONV_QUEUE_KEY, &ch.conversation_id);
        }
        if !ch.request_id.is_empty() {
            self.streaming_req_id = ch.request_id.clone();
            if is_done {
                self.parent_request_id = ch.request_id.clone();
            }
        }
        if !ch.response_id.is_empty() && is_done {
            self.parent_response_id = ch.response_id.clone();
        }
        if !ch.title.is_empty() {
            self.active_title = ch.title.clone();
        }

        if let Some(last) = self.messages.last_mut()
            && last.role == Role::Model
        {
            let now = Instant::now();
            let can_reparse = is_done
                || self
                    .last_stream_reparse
                    .is_none_or(|prev| now.duration_since(prev) >= STREAM_REPARSE_INTERVAL);

            if self.stream_markdown_dirty && can_reparse {
                last.append_raw_text(&ch.delta, &ch.text);
                last.markdown = markdown_view::ParsedMarkdown::parse(&last.raw_text);
                self.stream_markdown_dirty = false;
                self.last_stream_reparse = Some(Instant::now());
            } else if self.stream_markdown_dirty {
                last.append_raw_text(&ch.delta, &ch.text);
            } else {
                let deferred = last.push_delta(&ch.delta, &ch.text, !can_reparse);
                if deferred {
                    self.stream_markdown_dirty = true;
                } else if can_reparse && (!ch.delta.is_empty() || !ch.text.is_empty()) {
                    self.last_stream_reparse = Some(Instant::now());
                }
            }
            if !ch.thoughts.is_empty() {
                last.thoughts = ch.thoughts.clone();
            } else if !ch.thoughts_delta.is_empty() {
                last.thoughts.push_str(&ch.thoughts_delta);
            }
            if !ch.model.is_empty() {
                last.model_name = ch.model.clone();
            }
            if !ch.model_display_name.is_empty() {
                last.model_display_name = ch.model_display_name.clone();
            }
            if ch.memory_saved {
                last.memory_saved = true;
            }
            if !ch.segment_breaks.is_empty() {
                last.segment_breaks = ch.segment_breaks.clone();
            }
            if !ch.collapsed_browsers.is_empty() {
                last.collapsed_browsers = ch.collapsed_browsers.clone();
            }
            if !ch.model_files.is_empty() {
                last.model_files = ch.model_files.clone();
            }
            if !ch.request_id.is_empty() {
                last.request_id = ch.request_id.clone();
            }
            if !ch.response_id.is_empty() {
                last.response_id = ch.response_id.clone();
            }
            if !ch.target_device_name.is_empty() {
                last.target_device_name = ch.target_device_name.clone();
            }
            if !ch.status_text.is_empty() {
                last.status_text = ch.status_text.clone();
            }
            if !ch.artifacts.is_empty() {
                last.set_artifacts(ch.artifacts.clone());
            }
            if ch.follow_up.is_some() {
                last.follow_up = ch.follow_up.clone();
            }
            if ch.elicitations.is_some() {
                last.elicitations = ch.elicitations.clone();
            }
            if ch.confirmation_request.is_some() {
                last.confirmation_request = ch.confirmation_request.clone();
            }
            for act in &ch.tool_activities {
                let exists = last.tool_activities.iter_mut().find(|existing| {
                    (!act.id.is_empty() && existing.id == act.id)
                        || (act.id.is_empty()
                            && existing.id.is_empty()
                            && existing.name == act.name
                            && existing.tool_name == act.tool_name
                            && existing.explanation == act.explanation
                            && (existing.command == act.command
                                || existing.command.is_empty()
                                || act.command.is_empty()))
                });
                if let Some(existing) = exists {
                    tool_inspector::merge_tool_activity(existing, act);
                } else {
                    last.tool_activities.push(act.clone());
                }
            }
        }
    }

}
