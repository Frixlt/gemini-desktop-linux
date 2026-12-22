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
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dispatch_background_prompt(
        &mut self,
        conv_id: String,
        parent_request_id: String,
        parent_response_id: String,
        prompt: String,
        file_paths: Vec<PathBuf>,
        is_agent: bool,
        is_monothread: bool,
        bot_id: String,
        project_id: String,
    ) -> Task<Message> {
        self.pending_approval_convs.remove(&conv_id);
        let bg_seq = self.alloc_stream_seq();
        for c in &mut self.conversations {
            if c.conversation_id == conv_id {
                c.in_progress = true;
            }
        }
        let use_remote_device = is_agent || is_monothread;
        let target_dev = if use_remote_device {
            self.selected_target_device()
        } else {
            None
        };
        let target_device_id = target_dev.map(|d| d.device_id.clone()).unwrap_or_default();
        let target_device_name = target_dev
            .map(|d| d.device_name.clone())
            .unwrap_or_default();
        let (mode_category, mode_variant_id, supports_thinking) = match self.selected_model() {
            Some(m) => (m.mode_category, m.id.clone(), m.supports_thinking),
            None => (0, String::new(), false),
        };
        let thinking_level = if supports_thinking {
            self.thinking_level
        } else {
            0
        };
        let req = ChatStreamRequest {
            text: prompt,
            quoted_text: String::new(),
            conversation_id: conv_id.clone(),
            parent_request_id: parent_request_id.clone(),
            parent_response_id,
            temporary: false,
            bot_id: bot_id.clone(),
            project_id: project_id.clone(),
            mode_category,
            mode_variant_id,
            skip_thinking: false,
            thinking_level,
            feature_mode: 0,
            personal_intelligence: self.personal_intelligence,
            agent_task: use_remote_device,
            agent_direct_message: is_monothread,
            target_device_id,
            target_device_name,
            file_paths: file_paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
            fast_computer_use: false,
        };
        let (stream_task, handle) = Task::run(ipc::stream_chat(req), move |ev| {
            Message::StreamReceived(bg_seq, ev)
        })
        .abortable();
        self.bg_streams.insert(
            bg_seq,
            BackgroundStream {
                conv_id: Some(conv_id),
                req_id: parent_request_id,
                response_id: String::new(),
                confirmation_request: None,
                raw_text_len: 0,
                is_agent,
                is_monothread,
                bot_id,
                project_id,
                handle,
                temp_files: Vec::new(),
                started_at: Some(Instant::now()),
            },
        );
        stream_task
    }

    /// Detaches an in-flight stream to the background when switching chats so the
    /// sent message completes on the server instead of aborting mid-flight.
    pub(crate) fn detach_active_stream_to_background(&mut self) {
        if !self.is_streaming && self.stream_abort_handle.is_none() {
            return;
        }
        let old_seq = self.stream_seq;
        self.stream_seq = self.alloc_stream_seq();
        let handle = self.stream_abort_handle.take();
        let temp_files = std::mem::take(&mut self.stream_temp_files);
        let req_id = std::mem::take(&mut self.streaming_req_id);
        let conv_id = self.active_conv_id.clone();
        let is_agent = self.active_conv_is_agent || self.composer_mode == ComposerMode::Task;
        let is_monothread = self.active_conv_is_monothread;
        let bot_id = self.active_bot_id.clone().unwrap_or_default();
        let project_id = self.active_project_id.clone().unwrap_or_default();
        let (response_id, confirmation_request, raw_text_len) = self
            .messages
            .last()
            .filter(|m| m.role == Role::Model)
            .map(|m| {
                (
                    m.response_id.clone(),
                    m.confirmation_request.clone(),
                    m.raw_text.len(),
                )
            })
            .unwrap_or_else(|| (String::new(), None, 0));

        if let Some(handle) = handle {
            if let Some(cid) = conv_id.as_deref() {
                for c in &mut self.conversations {
                    if c.conversation_id == cid {
                        c.in_progress = true;
                    }
                }
            }
            let started_at = self.stream_started_at.take();
            self.bg_streams.insert(
                old_seq,
                BackgroundStream {
                    conv_id,
                    req_id,
                    response_id,
                    confirmation_request,
                    raw_text_len,
                    is_agent,
                    is_monothread,
                    bot_id,
                    project_id,
                    handle,
                    temp_files,
                    started_at,
                },
            );
        } else {
            self.stream_started_at = None;
            for path in temp_files {
                capture::remove_managed_media_file(&path);
            }
        }
        self.is_streaming = false;
        self.stream_had_attachments = false;
        self.stream_markdown_dirty = false;
    }

    pub(crate) fn has_bg_stream_for_active_conv(&self) -> bool {
        let Some(cid) = self.active_conv_id.as_deref() else {
            return false;
        };
        self.has_bg_stream_for_conv(cid)
    }

    pub(crate) fn has_bg_stream_for_conv(&self, cid: &str) -> bool {
        self.bg_streams
            .values()
            .any(|bg| bg.conv_id.as_deref() == Some(cid))
    }

    pub(crate) fn has_running_bg_tasks_for_active_conv(&self) -> bool {
        let Some(cid) = self.active_conv_id.as_deref() else {
            return false;
        };
        !self.inspector.running_tasks_for(cid).is_empty()
    }

    pub(crate) fn enqueue_current_composer(&mut self) -> Task<Message> {
        let raw_text = self.composer.text().trim().to_string();
        if raw_text.is_empty() && self.attached_files.is_empty() {
            return Task::none();
        }
        let reply_quote = self.reply_quote.take();
        let files = std::mem::take(&mut self.attached_files);
        self.attached_file_sizes.clear();
        let _ = std::mem::take(&mut self.attached_image_thumbs);
        self.composer = text_editor::Content::new();
        self.composer_has_text = false;
        let conv_key = self.active_queue_key();
        self.queued.enqueue(conv_key, raw_text, reply_quote, files);
        self.show_toast(t(self.locale, "Queued"));
        Task::none()
    }

    pub(crate) fn maybe_dispatch_next_queued(&mut self, conv_id: &str) -> Task<Message> {
        if !self.can_auto_dispatch_queued(conv_id) {
            return Task::none();
        }
        let Some(item) = self.queued.pop_first(conv_id) else {
            return Task::none();
        };
        let prompt = item.raw_text.clone();
        let files = item.file_paths.clone();
        if prompt.trim().is_empty() && files.is_empty() {
            return Task::none();
        }
        if self.active_conv_id.as_deref() == Some(conv_id) {
            self.active_section = ActiveSection::Chat;
            self.dispatch_prompt_with_quote(prompt, files, item.reply_quote)
        } else {
            let (is_agent, bot_id, project_id) = self
                .conversations
                .iter()
                .find(|c| c.conversation_id == conv_id)
                .map(|c| {
                    (
                        c.is_agent_conversation(),
                        c.bot_id.clone(),
                        c.project_id.clone(),
                    )
                })
                .unwrap_or((false, String::new(), String::new()));
            let (parent_req, parent_resp) = self
                .last_turn_ids
                .get(conv_id)
                .cloned()
                .unwrap_or_default();
            self.dispatch_background_prompt(
                conv_id.to_string(),
                parent_req,
                parent_resp,
                prompt,
                files,
                is_agent,
                false,
                bot_id,
                project_id,
            )
        }
    }

    pub(crate) fn record_turn_duration(&mut self, response_id: &str, request_id: &str, duration_ms: i64) {
        if duration_ms <= 0 {
            return;
        }
        let mut changed = false;
        for key in [response_id.trim(), request_id.trim()] {
            if !key.is_empty() && self.turn_durations.get(key).copied() != Some(duration_ms) {
                self.turn_durations.insert(key.to_string(), duration_ms);
                changed = true;
            }
        }
        if !changed {
            return;
        }
        const MAX_TURN_DURATIONS: usize = 500;
        if self.turn_durations.len() > MAX_TURN_DURATIONS {
            let drop_n = self.turn_durations.len() - MAX_TURN_DURATIONS;
            let keys: Vec<String> = self.turn_durations.keys().take(drop_n).cloned().collect();
            for k in keys {
                self.turn_durations.remove(&k);
            }
        }
        save_turn_durations(&self.turn_durations);
    }
}

pub(crate) fn turn_durations_path() -> Option<PathBuf> {
    if cfg!(test) && std::env::var_os("XDG_CACHE_HOME").is_none() {
        return None;
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|h| h.join(".cache"))
        })?;
    let profile = ipc::active_profile()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "default".to_string());
    let safe_profile: String = profile
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Some(
        base.join("gemini-remote")
            .join("turn_durations")
            .join(format!("{safe_profile}.json")),
    )
}

pub(crate) fn load_turn_durations() -> HashMap<String, i64> {
    let Some(path) = turn_durations_path() else {
        return HashMap::new();
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return HashMap::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub(crate) fn save_turn_durations(map: &HashMap<String, i64>) {
    let Some(path) = turn_durations_path() else {
        return;
    };
    let Some(dir) = path.parent() else {
        return;
    };
    let Ok(json) = serde_json::to_vec(map) else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

