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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    User,
    Model,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ActiveSection {
    Chat,
    Library,
    Images,
    Schedules,
    Student,
    Notebooks,
    GemsHub,
    Videos,
    Personalize,
    UsageLimits,
    Gem(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ComposerMode {
    Chat,
    Task,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ImagePreviewState {
    pub(crate) cache_key: String,
    pub(crate) title: String,
    pub(crate) source_url: String,
    pub(crate) zoom: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConvFilter {
    All,
    ChatsOnly,
    AgentsOnly,
    Ready,
    NeedsAttention,
    InProgress,
    PinnedOnly,
}

impl ConvFilter {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::ChatsOnly => "Chats",
            Self::AgentsOnly => "Subagents",
            Self::Ready => "Ready",
            Self::NeedsAttention => "Needs attention",
            Self::InProgress => "In progress",
            Self::PinnedOnly => "Pinned",
        }
    }
}

pub(crate) struct ChatMessage {
    pub(crate) role: Role,
    pub(crate) raw_text: String,
    pub(crate) quoted_text: String,
    pub(crate) markdown: markdown_view::ParsedMarkdown,
    pub(crate) thoughts: String,
    pub(crate) thoughts_expanded: bool,
    pub(crate) model_name: String,
    pub(crate) model_display_name: String,
    pub(crate) memory_saved: bool,
    pub(crate) segment_breaks: Vec<ResponseSegmentBreak>,
    pub(crate) collapsed_browsers: Vec<CollapsedBrowserBlock>,
    pub(crate) request_id: String,
    pub(crate) response_id: String,
    pub(crate) status_text: String,
    pub(crate) tool_activities: Vec<RemoteToolActivity>,
    /// User-selected expansion state for the tool activity card (`None` uses default: expanded while running, collapsed otherwise).
    pub(crate) tools_expanded: Option<bool>,
    pub(crate) target_device_name: String,
    pub(crate) attachments: Vec<String>,
    pub(crate) attachment_paths: Vec<PathBuf>,
    pub(crate) attachment_items: Vec<TurnAttachment>,
    pub(crate) generated_images: Vec<GeneratedImage>,
    pub(crate) model_files: Vec<TurnAttachment>,
    pub(crate) artifacts: Vec<TurnArtifact>,
    pub(crate) artifact_metas: Vec<markdown_view::ArtifactRenderMeta>,
    pub(crate) follow_up: Option<FollowUpPrompt>,
    pub(crate) elicitations: Option<ElicitationsGroup>,
    pub(crate) confirmation_request: Option<ToolConfirmation>,
    pub(crate) is_scheduled_run: bool,
    pub(crate) scheduled_title: String,
    pub(crate) aborted: bool,
    pub(crate) timestamp_unix: i64,
    pub(crate) duration_ms: i64,
}

impl ChatMessage {
    pub(crate) fn user(text: String, attachments: Vec<String>) -> Self {
        Self {
            role: Role::User,
            raw_text: text,
            quoted_text: String::new(),
            markdown: markdown_view::ParsedMarkdown::empty(),
            thoughts: String::new(),
            thoughts_expanded: false,
            model_name: String::new(),
            model_display_name: String::new(),
            memory_saved: false,
            segment_breaks: Vec::new(),
            collapsed_browsers: Vec::new(),
            request_id: String::new(),
            response_id: String::new(),
            status_text: String::new(),
            tool_activities: Vec::new(),
            tools_expanded: None,
            target_device_name: String::new(),
            attachments,
            attachment_paths: Vec::new(),
            attachment_items: Vec::new(),
            generated_images: Vec::new(),
            model_files: Vec::new(),
            artifacts: Vec::new(),
            artifact_metas: Vec::new(),
            follow_up: None,
            elicitations: None,
            confirmation_request: None,
            is_scheduled_run: false,
            scheduled_title: String::new(),
            aborted: false,
            timestamp_unix: 0,
            duration_ms: 0,
        }
    }

    pub(crate) fn model(text: String, thoughts: String, model_name: String) -> Self {
        let md = markdown_view::ParsedMarkdown::parse(&text);
        Self {
            role: Role::Model,
            raw_text: text,
            quoted_text: String::new(),
            markdown: md,
            thoughts,
            thoughts_expanded: false,
            model_name,
            model_display_name: String::new(),
            memory_saved: false,
            segment_breaks: Vec::new(),
            collapsed_browsers: Vec::new(),
            request_id: String::new(),
            response_id: String::new(),
            status_text: String::new(),
            tool_activities: Vec::new(),
            tools_expanded: None,
            target_device_name: String::new(),
            attachments: Vec::new(),
            attachment_paths: Vec::new(),
            attachment_items: Vec::new(),
            generated_images: Vec::new(),
            model_files: Vec::new(),
            artifacts: Vec::new(),
            artifact_metas: Vec::new(),
            follow_up: None,
            elicitations: None,
            confirmation_request: None,
            is_scheduled_run: false,
            scheduled_title: String::new(),
            aborted: false,
            timestamp_unix: 0,
            duration_ms: 0,
        }
    }

    pub(crate) fn set_artifacts(&mut self, artifacts: Vec<TurnArtifact>) {
        self.artifact_metas = artifacts
            .iter()
            .map(markdown_view::ArtifactRenderMeta::from_artifact)
            .collect();
        self.artifacts = artifacts;
    }

    pub(crate) fn display_model_label(&self) -> &str {
        if !self.model_display_name.trim().is_empty() {
            self.model_display_name.trim()
        } else {
            self.model_name.trim()
        }
    }

    pub(crate) fn append_raw_text(&mut self, delta: &str, full_text: &str) {
        if !delta.is_empty() && (full_text.is_empty() || full_text.starts_with(&self.raw_text)) {
            self.raw_text.push_str(delta);
        } else if !full_text.is_empty() && full_text != self.raw_text {
            self.raw_text = full_text.to_string();
        }
    }

    pub(crate) fn push_delta(&mut self, delta: &str, full_text: &str, defer_reparse: bool) -> bool {
        if !delta.is_empty() && (full_text.is_empty() || full_text.starts_with(&self.raw_text)) {
            let prev_ended_star = self.raw_text.ends_with('*');
            self.raw_text.push_str(delta);
            self.markdown
                .push_delta(prev_ended_star, delta, &self.raw_text, defer_reparse)
        } else if !full_text.is_empty() && full_text != self.raw_text {
            self.raw_text = full_text.to_string();
            if defer_reparse {
                true
            } else {
                self.markdown = markdown_view::ParsedMarkdown::parse(&self.raw_text);
                false
            }
        } else {
            false
        }
    }
}

/// Per-model-message expand/collapse UI state preserved across turn reloads (`TurnsLoaded`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MessageExpandState {
    pub(crate) tools_expanded: Option<bool>,
    pub(crate) thoughts_expanded: bool,
    pub(crate) duration_ms: i64,
}

impl MessageExpandState {
    pub(crate) fn has_override(self) -> bool {
        self.tools_expanded.is_some() || self.thoughts_expanded || self.duration_ms > 0
    }
}

/// Extracts user-selected expand/collapse states from existing messages and restores them onto reloaded turns.
#[derive(Default)]
pub(crate) struct ExpandedStateSnapshot {
    pub(crate) by_response_id: HashMap<String, MessageExpandState>,
    pub(crate) by_request_id: HashMap<String, MessageExpandState>,
    pub(crate) by_model_ordinal: Vec<(bool, MessageExpandState)>,
}

impl ExpandedStateSnapshot {
    pub(crate) fn capture(messages: &[ChatMessage]) -> Self {
        let has_any_override = messages.iter().any(|m| {
            m.role == Role::Model
                && (m.tools_expanded.is_some() || m.thoughts_expanded || m.duration_ms > 0)
        });
        if !has_any_override {
            return Self::default();
        }
        let mut snap = Self::default();
        for m in messages.iter().filter(|m| m.role == Role::Model) {
            let state = MessageExpandState {
                tools_expanded: m.tools_expanded,
                thoughts_expanded: m.thoughts_expanded,
                duration_ms: m.duration_ms,
            };
            let has_id = !m.response_id.is_empty() || !m.request_id.is_empty();
            if state.has_override() {
                if !m.response_id.is_empty() {
                    snap.by_response_id.insert(m.response_id.clone(), state);
                }
                if !m.request_id.is_empty() {
                    snap.by_request_id.insert(m.request_id.clone(), state);
                }
            }
            snap.by_model_ordinal.push((has_id, state));
        }
        snap
    }

    pub(crate) fn restore(
        &self,
        response_id: &str,
        request_id: &str,
        model_ordinal: usize,
    ) -> Option<MessageExpandState> {
        if self.by_model_ordinal.is_empty() {
            return None;
        }
        if !response_id.is_empty()
            && let Some(st) = self.by_response_id.get(response_id)
        {
            return Some(*st);
        }
        if !request_id.is_empty()
            && let Some(st) = self.by_request_id.get(request_id)
        {
            return Some(*st);
        }
        let new_has_id = !response_id.is_empty() || !request_id.is_empty();
        self.by_model_ordinal
            .get(model_ordinal)
            .and_then(|(old_has_id, st)| {
                (st.has_override() && (!new_has_id || !*old_has_id)).then_some(*st)
            })
    }
}

pub(crate) struct CanvasPreviewState {
    pub(crate) msg_idx: usize,
    pub(crate) art_idx: usize,
    pub(crate) artifact: TurnArtifact,
    pub(crate) parsed_markdown: Option<markdown_view::ParsedMarkdown>,
    pub(crate) show_raw: bool,
}


pub(crate) struct BackgroundStream {
    pub(crate) conv_id: Option<String>,
    pub(crate) req_id: String,
    pub(crate) response_id: String,
    pub(crate) confirmation_request: Option<ToolConfirmation>,
    pub(crate) raw_text_len: usize,
    pub(crate) is_agent: bool,
    pub(crate) is_monothread: bool,
    pub(crate) bot_id: String,
    pub(crate) project_id: String,
    pub(crate) handle: task::Handle,
    pub(crate) temp_files: Vec<PathBuf>,
    pub(crate) started_at: Option<Instant>,
}

