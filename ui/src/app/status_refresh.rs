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
    pub(crate) fn is_conv_summary_in_progress(&self, c: &ConversationSummary) -> bool {
        c.in_progress
            || c.is_state_running()
            || (self.is_streaming
                && self.active_conv_id.as_deref() == Some(c.conversation_id.as_str()))
            || self
                .remote_in_progress_convs
                .contains(c.conversation_id.as_str())
    }

    pub(crate) fn is_conv_needing_approval(&self, c: &ConversationSummary) -> bool {
        self.pending_approval_convs
            .contains(c.conversation_id.as_str())
            || c.is_state_waiting_for_user()
    }

    pub(crate) fn has_any_in_progress_conversation(&self) -> bool {
        self.is_streaming
            || !self.remote_in_progress_convs.is_empty()
            || self
                .conversations
                .iter()
                .any(|c| c.in_progress || c.is_state_running())
    }

    pub(crate) fn has_active_pending_final_sync(&self) -> bool {
        self.pending_final_sync
            .as_ref()
            .is_some_and(|(cid, deadline, _, _)| {
                self.active_conv_id.as_deref() == Some(cid.as_str()) && Instant::now() < *deadline
            })
    }

    pub(crate) fn arm_pending_final_sync(&mut self, conv_id: &str) {
        if conv_id.is_empty() || self.active_conv_id.as_deref() != Some(conv_id) {
            return;
        }
        let baseline_count = self.messages.len();
        let baseline_text_len = self
            .messages
            .last()
            .filter(|m| m.role == Role::Model)
            .map(|m| m.raw_text.trim().len())
            .unwrap_or(0);
        let new_deadline = Instant::now() + Duration::from_secs(20);
        if let Some((ref existing_cid, existing_deadline, existing_count, existing_len)) =
            self.pending_final_sync
            && existing_cid == conv_id
            && Instant::now() < existing_deadline
        {
            self.pending_final_sync = Some((
                conv_id.to_string(),
                existing_deadline.max(new_deadline),
                existing_count.max(baseline_count),
                if baseline_count > existing_count {
                    baseline_text_len
                } else {
                    existing_len.max(baseline_text_len)
                },
            ));
            return;
        }
        self.pending_final_sync = Some((
            conv_id.to_string(),
            new_deadline,
            baseline_count,
            baseline_text_len,
        ));
    }

    pub(crate) fn sync_remote_in_progress_from_status(&mut self, running: &[String]) {
        self.remote_in_progress_convs.clear();
        for id in running {
            let trimmed = id.trim();
            if !trimmed.is_empty() {
                self.remote_in_progress_convs.insert(trimmed.to_string());
            }
        }
        for c in &mut self.conversations {
            if c.in_progress && !self.remote_in_progress_convs.contains(c.conversation_id.as_str())
            {
                c.in_progress = false;
            }
        }
    }

    pub(crate) fn picker_models(&self) -> Vec<&BardModeOption> {
        let in_picker: Vec<&BardModeOption> =
            self.models.iter().filter(|m| m.in_picker).collect();
        if !in_picker.is_empty() {
            in_picker
        } else {
            self.models.iter().collect()
        }
    }

    pub(crate) fn selected_model(&self) -> Option<&BardModeOption> {
        if let Some(id) = &self.selected_model_id
            && let Some(found) = self.models.iter().find(|m| &m.id == id)
        {
            return Some(found);
        }
        self.picker_models().into_iter().next()
    }

    pub(crate) fn find_bot(&self, id: &str) -> Option<&BotSummary> {
        self.bots.iter().find(|b| b.id == id)
    }

    /// Builds the target device list scoped strictly to this account's own local PC
    /// so stale/other-account devices never hijack tool dispatch.
    pub(crate) fn rebuild_cached_remote_devices(&mut self) {
        if !self.remote_status.device_id.is_empty() {
            let mut local = self
                .devices
                .iter()
                .find(|d| d.device_id.eq_ignore_ascii_case(&self.remote_status.device_id))
                .cloned()
                .unwrap_or_else(|| RegisteredDevice {
                    device_id: self.remote_status.device_id.clone(),
                    device_name: self.remote_status.device_name.clone(),
                    remote_enabled: self.remote_status.remote_enabled,
                    tool_count: self.remote_status.tool_count,
                    folders: Some(self.remote_status.connected_folders.clone()),
                });
            if !self.remote_status.device_name.is_empty() {
                local.device_name = self.remote_status.device_name.clone();
            }
            local.remote_enabled = self.remote_status.remote_enabled;
            if self.remote_status.tool_count > 0 {
                local.tool_count = self.remote_status.tool_count;
            }
            local.folders = Some(self.remote_status.connected_folders.clone());
            self.cached_remote_devices = vec![local];
            return;
        }
        self.cached_remote_devices.clear();
    }

    /// Returns selectable remote devices merged from server registrations and local daemon status.
    pub(crate) fn available_remote_devices(&self) -> &[RegisteredDevice] {
        &self.cached_remote_devices
    }

    /// Returns the remote device currently targeted in Task mode.
    pub(crate) fn selected_target_device(&self) -> Option<&RegisteredDevice> {
        let all = self.available_remote_devices();
        if let Some(id) = &self.selected_device_id
            && let Some(found) = all.iter().find(|d| d.device_id.eq_ignore_ascii_case(id))
        {
            return Some(found);
        }
        all.iter()
            .find(|d| d.remote_enabled)
            .or_else(|| all.first())
    }

    pub(crate) fn ensure_selected_device(&mut self) {
        self.rebuild_cached_remote_devices();
        let valid = self.selected_device_id.as_ref().is_some_and(|id| {
            self.cached_remote_devices
                .iter()
                .any(|d| d.device_id.eq_ignore_ascii_case(id))
        });
        if !valid {
            self.selected_device_id = self
                .cached_remote_devices
                .iter()
                .find(|d| d.remote_enabled)
                .or_else(|| self.cached_remote_devices.first())
                .map(|d| d.device_id.clone());
        }
    }

    pub(crate) fn trigger_tos_modal(&mut self) -> Task<Message> {
        self.error_banner = None;
        self.tos_modal_open = true;
        self.tos_error = None;
        if !self.tos_loading && self.tos_data.is_none() {
            self.tos_loading = true;
            return Task::perform(ipc::get_terms_of_service(), Message::TosLoaded);
        }
        Task::none()
    }

    pub(crate) fn reload_conversations(&mut self) -> Task<Message> {
        self.conv_list_seq = self.conv_list_seq.wrapping_add(1);
        self.conversations_loading = true;
        self.loading_more_conversations = false;
        Task::perform(ipc::list_conversations(60), Message::ConversationsLoaded)
    }

    pub(crate) fn refresh_active_conversation(&mut self, include_sidebar: bool) -> Task<Message> {
        if self.is_streaming
            || self.loading_history
            || self.active_section != ActiveSection::Chat
        {
            return Task::none();
        }
        if self.refreshing_conversation {
            if include_sidebar && !self.manual_refresh_in_flight {
                self.manual_refresh_pending = true;
            }
            return Task::none();
        }
        let Some(conv_id) = self.active_conv_id.clone() else {
            return if include_sidebar {
                self.reload_conversations()
            } else {
                Task::none()
            };
        };
        self.refreshing_conversation = true;
        self.manual_refresh_in_flight = include_sidebar;
        self.manual_refresh_pending = false;
        self.last_conv_refresh_at = Some(Instant::now());
        self.preserve_scroll_on_turns_load = true;
        self.conv_load_seq = self.conv_load_seq.wrapping_add(1);
        let seq = self.conv_load_seq;
        if self.active_conv_is_monothread {
            let mono_task = Task::perform(
                ipc::get_agent_monothread(conv_id, 30, String::new()),
                move |res| Message::AgentMonothreadLoaded(seq, res.map(Box::new)),
            );
            let runs_task = Task::perform(ipc::list_agent_runs(true), Message::AgentRunsLoaded);
            return if include_sidebar {
                Task::batch([self.reload_conversations(), mono_task, runs_task])
            } else {
                Task::batch([mono_task, runs_task])
            };
        }
        let id_for_cb = conv_id.clone();
        let turns_task = Task::perform(ipc::list_turns(conv_id, 50), move |res| {
            Message::TurnsLoaded(seq, id_for_cb, res)
        });
        if include_sidebar {
            Task::batch([self.reload_conversations(), turns_task])
        } else {
            turns_task
        }
    }

    pub(crate) fn refresh_all_data(&mut self, include_recovery_init: bool) -> Task<Message> {
        self.error_banner = None;
        self.usage_loading = true;
        self.models_loading = true;
        self.bots_loading = true;
        self.notebooks_loading = true;
        self.schedules_loading = true;
        self.library_loading = true;
        let conv_task = self.reload_conversations();
        let mut tasks = vec![
            Task::perform(ipc::health(), Message::HealthLoaded),
            Task::perform(ipc::get_profile(), Message::ProfileLoaded),
            Task::perform(ipc::get_usage(), Message::UsageLoaded),
            Task::perform(ipc::list_models(), Message::ModelsLoaded),
            Task::perform(ipc::list_bots(), Message::BotsLoaded),
            Task::perform(ipc::list_devices(), Message::DevicesLoaded),
            Task::perform(ipc::get_remote_status(), Message::RemoteStatusLoaded),
            conv_task,
            Task::perform(ipc::list_notebooks(), Message::NotebooksLoaded),
            Task::perform(ipc::list_schedules(), Message::SchedulesLoaded),
            Task::perform(ipc::list_library(), Message::LibraryLoaded),
        ];
        if include_recovery_init {
            tasks.push(Task::perform(ipc::get_preferences(), Message::PreferencesLoaded));
            if self.avatar_handle.is_none() {
                tasks.push(Task::perform(ipc::get_avatar_bytes(), Message::AvatarLoaded));
            }
        }
        Task::batch(tasks)
    }

    pub(crate) fn recover_daemon_if_disconnected(&mut self, device_name: &str) -> Task<Message> {
        self.daemon_connecting = false;
        if self.daemon_connected {
            return Task::none();
        }
        self.daemon_connected = true;
        if !device_name.is_empty() {
            self.daemon_label = device_name.to_string();
        }
        self.refresh_all_data(true)
    }

}

pub(crate) const AUTO_REFRESH_COOLDOWN: Duration = Duration::from_millis(800);

impl App {
    pub(crate) fn can_paste_clipboard_image_globally(&self) -> bool {
        matches!(
            self.active_section,
            ActiveSection::Chat | ActiveSection::Gem(_)
        ) && !self.search_modal_open
            && !self.settings_modal_open
            && !self.notebook_editor_open
            && self.canvas_preview.is_none()
            && self.debug_info_msg_idx.is_none()
            && self.renaming_conv_id.is_none()
    }
}

pub(crate) fn is_refresh_shortcut(key: &keyboard::Key, modifiers: keyboard::Modifiers) -> bool {
    if modifiers.control() {
        matches!(key, keyboard::Key::Character(ch) if matches!(ch.as_str(), "r" | "R"))
    } else {
        matches!(key, keyboard::Key::Named(keyboard::key::Named::F5))
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn should_auto_refresh_conversation(
    active_conv_id: Option<&str>,
    event_session_id: &str,
    in_chat_section: bool,
    is_streaming: bool,
    refreshing_in_flight: bool,
    last_refresh: Option<Instant>,
    now: Instant,
    cooldown: Duration,
) -> bool {
    if !in_chat_section || is_streaming || refreshing_in_flight {
        return false;
    }
    let session_id = event_session_id.trim();
    if session_id.is_empty() || active_conv_id != Some(session_id) {
        return false;
    }
    if let Some(prev) = last_refresh
        && now.saturating_duration_since(prev) < cooldown
    {
        return false;
    }
    true
}

pub(crate) fn usage_bucket_sort_key(b: &ipc::UsageBucket) -> i32 {
    if b.bucket_type > 0 {
        return b.bucket_type;
    }
    match b.label.trim() {
        "Current usage" => 1,
        "Weekly limit" => 2,
        _ => i32::MAX,
    }
}

