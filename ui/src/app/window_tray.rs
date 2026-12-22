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
    pub(crate) fn sync_tray_state(&self) {
        if let Some(tx) = &self.tray_tx {
            let profile_badge = ipc::active_profile().unwrap_or_default();
            let account_label = if !self.profile.email.trim().is_empty() {
                self.profile.email.trim().to_string()
            } else if !self.profile.name.trim().is_empty() {
                self.profile.name.trim().to_string()
            } else if !profile_badge.is_empty() {
                format!("Profile {profile_badge}")
            } else {
                "Default".to_string()
            };
            tx.sync(
                self.main_window.is_some(),
                self.locale,
                self.daemon_connected,
                self.remote_status.remote_enabled,
                self.remote_status.punctual_connected,
                &self.remote_status.current_tool,
                self.is_streaming,
                &account_label,
                &profile_badge,
            );
        }
    }

    pub(crate) fn open_or_focus_window(&mut self) -> Task<Message> {
        if let Some(id) = self.main_window {
            return window::gain_focus(id);
        }
        let (id, open_task) = window::open(Self::main_window_settings());
        self.main_window = Some(id);
        open_task.map(Message::WindowOpened)
    }

    pub(crate) fn hide_window_to_tray(&mut self) -> Task<Message> {
        if let Some(id) = self.main_window.take() {
            self.release_hidden_window_caches();
            window::close(id)
        } else {
            Task::none()
        }
    }

    /// Clears regenerable image/canvas caches and toast timers when hiding to tray to cut background RAM and wakeups.
    pub(crate) fn release_hidden_window_caches(&mut self) {
        self.library_image_cache.clear();
        self.library_image_sizes.clear();
        self.library_image_bytes = 0;
        self.library_image_order.clear();
        self.failed_image_keys.clear();
        self.failed_image_order.clear();
        self.clear_canvas_caches();
        self.toast = None;
    }

    pub(crate) fn sync_system_theme_if_needed(&mut self) {
        if self.theme_mode == ThemeMode::System {
            let cur = AppTheme::current_omarchy_generation().unwrap_or_default();
            if cur != self.palette.generation {
                let next = AppTheme::load_with_mode(self.theme_mode, self.system_dark_fallback);
                self.set_palette(next);
            }
        }
    }

    pub(crate) fn preload_active_chat_images(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        let mut preload_count = 0usize;
        for msg in self.messages.iter().rev() {
            for att in &msg.attachment_items {
                if preload_count < 24 && is_attachment_image(att) && !att.url.is_empty() {
                    let key = markdown_view::turn_attachment_cache_key(&att.url);
                    if !self.library_image_cache.contains_key(&key)
                        && !self.failed_image_keys.contains(&key)
                        && self.inflight_image_keys.insert(key.clone())
                    {
                        if let Some(local_path) = resolve_local_file_link(&att.url) {
                            tasks.push(Task::perform(
                                async move {
                                    tokio::task::spawn_blocking(move || std::fs::read(&local_path))
                                        .await
                                        .map_err(|e| format!("Failed to read local image: {e}"))?
                                        .map_err(|e| format!("Failed to read local image: {e}"))
                                },
                                move |r| Message::LibraryImageLoaded(key, r),
                            ));
                        } else {
                            let url = att.url.clone();
                            tasks.push(Task::perform(ipc::fetch_library_image(url), move |r| {
                                Message::LibraryImageLoaded(key, r)
                            }));
                        }
                        preload_count += 1;
                    }
                }
            }
            for img in &msg.generated_images {
                if preload_count < 24 && !img.url.is_empty() {
                    let key = markdown_view::generated_image_cache_key(&img.url);
                    if !self.library_image_cache.contains_key(&key)
                        && !self.failed_image_keys.contains(&key)
                        && self.inflight_image_keys.insert(key.clone())
                    {
                        let url = img.url.clone();
                        tasks.push(Task::perform(ipc::fetch_library_image(url), move |r| {
                            Message::LibraryImageLoaded(key, r)
                        }));
                        preload_count += 1;
                    }
                }
            }
            for path in msg.markdown.local_image_paths() {
                if preload_count < 24 && path.is_absolute() && path.exists() {
                    let key = markdown_view::local_image_cache_key(&path);
                    if !self.library_image_cache.contains_key(&key)
                        && !self.failed_image_keys.contains(&key)
                        && self.inflight_image_keys.insert(key.clone())
                    {
                        tasks.push(Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || std::fs::read(&path))
                                    .await
                                    .map_err(|e| format!("Failed to read local image: {e}"))?
                                    .map_err(|e| format!("Failed to read local image: {e}"))
                            },
                            move |r| Message::LibraryImageLoaded(key, r),
                        ));
                        preload_count += 1;
                    }
                }
            }
            for act in &msg.tool_activities {
                for img_path_str in &act.viewed_images {
                    let path = PathBuf::from(img_path_str);
                    if preload_count < 24 && path.is_absolute() && path.is_file() {
                        let key = markdown_view::local_image_cache_key(&path);
                        if !self.library_image_cache.contains_key(&key)
                            && !self.failed_image_keys.contains(&key)
                            && self.inflight_image_keys.insert(key.clone())
                        {
                            tasks.push(Task::perform(
                                async move {
                                    tokio::task::spawn_blocking(move || std::fs::read(&path))
                                        .await
                                        .map_err(|e| format!("Failed to read local image: {e}"))?
                                        .map_err(|e| format!("Failed to read local image: {e}"))
                                },
                                move |r| Message::LibraryImageLoaded(key, r),
                            ));
                            preload_count += 1;
                        }
                    }
                }
            }
            if preload_count >= 24 {
                break;
            }
        }
        if tasks.is_empty() {
            Task::none()
        } else {
            Task::batch(tasks)
        }
    }

    pub(crate) fn load_local_image_on_demand(
        &mut self,
        path: PathBuf,
        key: String,
    ) -> Task<Message> {
        if !path.is_absolute() || !path.is_file() {
            return Task::none();
        }
        if self.library_image_cache.contains_key(&key) {
            return Task::none();
        }
        self.failed_image_keys.remove(&key);
        if !self.inflight_image_keys.insert(key.clone()) {
            return Task::none();
        }
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || std::fs::read(&path))
                    .await
                    .map_err(|e| format!("Failed to read local image: {e}"))?
                    .map_err(|e| format!("Failed to read local image: {e}"))
            },
            move |r| Message::LibraryImageLoaded(key, r),
        )
    }

    pub(crate) fn preload_visible_images(&mut self) -> Task<Message> {
        match self.active_section {
            ActiveSection::Library | ActiveSection::Images => self.preload_library_images(),
            ActiveSection::Chat => self.preload_active_chat_images(),
            _ => Task::none(),
        }
    }

    pub(crate) fn quit_app(&mut self) -> Task<Message> {
        self.cancel_active_stream();
        for (_, bg) in self.bg_streams.drain() {
            bg.handle.abort();
            for path in bg.temp_files {
                capture::remove_managed_media_file(&path);
            }
        }
        for path in std::mem::take(&mut self.attached_files) {
            capture::remove_managed_media_file(&path);
        }
        if let Some(rec) = self.voice_recorder.take() {
            drop(rec);
        }
        iced::exit()
    }

    pub(crate) fn set_palette(&mut self, next: AppTheme) {
        self.cached_iced_theme = next.to_iced_theme();
        self.palette = next;
        self.clear_canvas_caches();
    }

    /// Prepare a fresh Chat-mode conversation for prompts triggered from non-chat pages
    /// (Image, Video, Learning, Gem, Memory Import) so Task mode doesn't route them to a PC.
    pub(crate) fn reset_for_page_prompt(&mut self, clear_bot: bool) {
        self.reset_chat_state(clear_bot);
        self.composer_mode = ComposerMode::Chat;
    }

    pub(crate) fn reset_chat_state(&mut self, clear_bot: bool) {
        self.detach_active_stream_to_background();
        self.active_section = ActiveSection::Chat;
        if clear_bot {
            self.active_bot_id = None;
        }
        self.active_conv_id = None;
        self.active_conv_is_agent = false;
        self.active_conv_is_monothread = false;
        self.monothread_topic_clusters.clear();
        self.agent_runs_open = false;
        self.active_project_id = None;
        self.active_title.clear();
        self.parent_request_id.clear();
        self.parent_response_id.clear();
        self.pending_scroll_request_id = None;
        self.messages.clear();
        self.message_feedback.clear();
        self.renaming_conv_id = None;
        self.header_conv_menu_open = false;
        self.canvas_preview = None;
        self.chat_scrolled_up = false;
        self.branching_msg_idx = None;
        self.loading_history = false;
        self.refreshing_conversation = false;
        self.manual_refresh_in_flight = false;
        self.manual_refresh_pending = false;
        self.pending_final_sync = None;
        self.expanded_tool_cards.clear();
        self.expanded_confirmation_msgs.clear();
        self.last_cleared_confirmation = None;
        self.reply_quote = None;
        self.queued.cancel_edit();
        self.preserve_scroll_on_turns_load = false;
        self.error_banner = None;
        self.conv_load_seq = self.conv_load_seq.wrapping_add(1);
    }

    /// Switch an empty new chat to Task mode when `start_in_task_mode` is enabled.
    pub(crate) fn apply_start_mode(&mut self) {
        let blank = self.active_conv_id.is_none()
            && !self.active_conv_is_monothread
            && self.messages.is_empty();
        if self.start_in_task_mode && blank && self.composer_mode != ComposerMode::Task {
            self.composer_mode = ComposerMode::Task;
            self.welcome_glow_cache.clear();
        }
    }

    pub(crate) fn clear_canvas_caches(&mut self) {
        self.welcome_glow_cache.clear();
        self.avatar_mask_cache.clear();
        self.usage_ring_cache.clear();
    }

    pub(crate) fn preload_library_images(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for item in &self.library_items {
            if item.kind == "image"
                && !item.url.is_empty()
                && !self.library_image_cache.contains_key(&item.id)
                && !self.failed_image_keys.contains(&item.id)
                && !self.inflight_image_keys.contains(&item.id)
            {
                let id = item.id.clone();
                let url = item.url.clone();
                self.inflight_image_keys.insert(id.clone());
                tasks.push(Task::perform(ipc::fetch_library_image(url), move |r| {
                    Message::LibraryImageLoaded(id, r)
                }));
                if tasks.len() >= 24 {
                    break;
                }
            }
        }
        if tasks.is_empty() {
            Task::none()
        } else {
            Task::batch(tasks)
        }
    }

}
