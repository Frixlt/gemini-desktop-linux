#![allow(clippy::result_large_err)]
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
    pub(super) fn update_conv_actions(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::RefreshActiveConversation => self.refresh_active_conversation(true),
            Message::PulseTick => {
                self.in_progress_pulse_phase = (self.in_progress_pulse_phase + 1) % 4;
                if let Some((ref cid, deadline, _, _)) = self.pending_final_sync
                    && (Instant::now() >= deadline
                        || self.active_conv_id.as_deref() != Some(cid.as_str()))
                {
                    self.pending_final_sync = None;
                }
                if self.active_section == ActiveSection::Chat
                    && !self.is_streaming
                    && !self.refreshing_conversation
                    && !self.loading_history
                    && let Some(active_id) = self.active_conv_id.clone()
                {
                    let active_in_progress = self.remote_in_progress_convs.contains(&active_id)
                        || self
                            .conversations
                            .iter()
                            .any(|c| c.conversation_id == active_id && c.in_progress);
                    let active_pending_final = self.has_active_pending_final_sync();
                    let min_interval = if active_pending_final {
                        Duration::from_secs(2)
                    } else {
                        Duration::from_secs(3)
                    };
                    if (active_in_progress || active_pending_final)
                        && self
                            .last_conv_refresh_at
                            .is_none_or(|prev| prev.elapsed() >= min_interval)
                    {
                        return self.refresh_active_conversation(false);
                    }
                }
                Task::none()
            }
            Message::LoadingFrame(now) => {
                if self.loading_last_frame.is_none_or(|prev| {
                    now.saturating_duration_since(prev) > Duration::from_millis(500)
                }) {
                    self.loading_origin = Some(now);
                }
                self.loading_last_frame = Some(now);
                let origin = *self.loading_origin.get_or_insert(now);
                self.loading_phase =
                    (now.saturating_duration_since(origin).as_secs_f32() / loading::CYCLE_SECS)
                        .fract();
                Task::none()
            }
            Message::TurnsLoaded(seq, conv_id, Ok(res)) => {
                if seq != self.conv_load_seq
                    || self.is_streaming
                    || self.active_conv_id.as_deref() != Some(conv_id.as_str())
                {
                    if seq == self.conv_load_seq {
                        self.refreshing_conversation = false;
                        self.manual_refresh_in_flight = false;
                        self.preserve_scroll_on_turns_load = false;
                    }
                    return Task::none();
                }
                self.loading_history = false;
                self.refreshing_conversation = false;
                self.manual_refresh_in_flight = false;
                let preserve_scroll = std::mem::take(&mut self.preserve_scroll_on_turns_load);
                let mut turns: Vec<ConversationTurn> = res.turns;
                if turns.len() > 1
                    && turns[0].timestamp_unix > turns[turns.len() - 1].timestamp_unix
                {
                    turns.reverse();
                }
                let prev_expand_states = ExpandedStateSnapshot::capture(&self.messages);
                self.messages.clear();
                self.message_feedback.clear();
                let mut scroll_task = if preserve_scroll || self.chat_scrolled_up {
                    Task::none()
                } else {
                    Self::scroll_to_bottom()
                };

                let mut model_ordinal = 0usize;
                for t in &turns {
                    if !t.user_text.is_empty() || !t.user_attachments.is_empty() {
                        let names: Vec<String> = t
                            .user_attachments
                            .iter()
                            .filter(|a| !a.name.is_empty())
                            .map(|a| a.name.clone())
                            .collect();
                        let mut um = ChatMessage::user(t.user_text.clone(), names);
                        um.quoted_text = t.quoted_text.clone();
                        um.timestamp_unix = t.timestamp_unix;
                        um.attachment_items = t.user_attachments.clone();
                        self.messages.push(um);
                    }
                    if !t.model_text.is_empty()
                        || !t.thoughts.is_empty()
                        || !t.tool_activities.is_empty()
                        || !t.generated_images.is_empty()
                        || !t.model_files.is_empty()
                        || !t.artifacts.is_empty()
                        || t.follow_up.is_some()
                        || t.elicitations.is_some()
                        || t.confirmation_request.is_some()
                        || t.aborted
                    {
                        let mut m = ChatMessage::model(
                            t.model_text.clone(),
                            t.thoughts.clone(),
                            t.model_attribution.clone(),
                        );
                        m.model_display_name = t.model_display_name.clone();
                        m.memory_saved = t.memory_saved;
                        m.segment_breaks = t.segment_breaks.clone();
                        m.collapsed_browsers = t.collapsed_browsers.clone();
                        m.request_id = t.request_id.clone();
                        m.response_id = t.response_id.clone();
                        m.status_text = t.status_text.clone();
                        m.tool_activities = t.tool_activities.clone();
                        m.generated_images = t.generated_images.clone();
                        m.model_files = t.model_files.clone();
                        m.set_artifacts(t.artifacts.clone());
                        m.follow_up = t.follow_up.clone();
                        m.elicitations = t.elicitations.clone();
                        m.confirmation_request = t.confirmation_request.clone();
                        m.is_scheduled_run = t.is_scheduled_run;
                        m.scheduled_title = t.scheduled_title.clone();
                        m.aborted = t.aborted;
                        m.timestamp_unix = t.timestamp_unix;
                        if let Some(prev) = prev_expand_states.restore(
                            &m.response_id,
                            &m.request_id,
                            model_ordinal,
                        ) {
                            m.tools_expanded = prev.tools_expanded;
                            m.thoughts_expanded = prev.thoughts_expanded;
                            if prev.duration_ms > 0 {
                                m.duration_ms = prev.duration_ms;
                                self.record_turn_duration(
                                    &m.response_id,
                                    &m.request_id,
                                    prev.duration_ms,
                                );
                            }
                        }
                        if m.duration_ms == 0 {
                            let cached = (!m.response_id.is_empty())
                                .then(|| self.turn_durations.get(&m.response_id).copied())
                                .flatten()
                                .or_else(|| {
                                    (!m.request_id.is_empty())
                                        .then(|| self.turn_durations.get(&m.request_id).copied())
                                        .flatten()
                                });
                            if let Some(ms) = cached
                                && ms > 0
                            {
                                m.duration_ms = ms;
                            }
                        }
                        model_ordinal += 1;
                        self.messages.push(m);
                    }
                }
                if turns.iter().any(|t| !t.tool_activities.is_empty()) {
                    self.active_conv_is_agent = true;
                    self.composer_mode = ComposerMode::Task;
                }
                if let Some(last) = turns.last() {
                    self.parent_request_id = last.request_id.clone();
                    self.parent_response_id = last.response_id.clone();
                }
                if !self.is_streaming {
                    self.cleanup_stream_temp_files();
                }
                if let Some((ref pending_cid, _, baseline_count, baseline_text_len)) =
                    self.pending_final_sync
                    && pending_cid == &conv_id
                    && !self.remote_in_progress_convs.contains(&conv_id)
                {
                    let final_arrived = self
                        .messages
                        .last()
                        .filter(|m| m.role == Role::Model)
                        .is_some_and(|m| {
                            let text_len = m.raw_text.trim().len();
                            let has_final = text_len > 0
                                || m.confirmation_request.is_some()
                                || m.aborted;
                            has_final
                                && (self.messages.len() > baseline_count
                                    || text_len > baseline_text_len
                                    || baseline_text_len == 0)
                        });
                    if final_arrived {
                        self.pending_final_sync = None;
                    }
                }
                if let Some(target_req) = self.pending_scroll_request_id.take()
                    && let Some(pos) = self
                        .messages
                        .iter()
                        .position(|m| m.request_id == target_req)
                    && !self.messages.is_empty()
                {
                    let denom = self.messages.len().saturating_sub(1).max(1) as f32;
                    let ratio = (pos as f32 / denom).clamp(0.0, 1.0);
                    scroll_task = operation::snap_to(
                        CHAT_SCROLL_ID,
                        operation::RelativeOffset { x: 0.0, y: ratio },
                    );
                }
                let mut batch = vec![scroll_task, self.preload_active_chat_images()];
                if let Some(last) = self.messages.last().filter(|m| m.role == Role::Model)
                    && (!last.request_id.is_empty() || !last.response_id.is_empty())
                {
                    self.last_turn_ids.insert(
                        conv_id.clone(),
                        (last.request_id.clone(), last.response_id.clone()),
                    );
                }
                if let Some(last) = self.messages.last().filter(|m| m.role == Role::Model)
                    && let Some(conf) = last.confirmation_request.clone()
                {
                    if self.auto_approve_confirmations
                        && !self.is_streaming
                        && !self.has_bg_stream_for_active_conv()
                    {
                        let key = Self::confirmation_dedup_key(
                            &conv_id,
                            &last.request_id,
                            &last.response_id,
                            &conf,
                            last.raw_text.len(),
                        );
                        if self.auto_approved_response_ids.insert(key) {
                            let approve_text = if conf.approve_text.trim().is_empty() {
                                t(self.locale, "Allow").to_string()
                            } else {
                                conf.approve_text
                            };
                            if let Some(last_mut) = self.messages.last_mut() {
                                last_mut.confirmation_request = None;
                            }
                            self.pending_approval_convs.remove(&conv_id);
                            self.show_toast(t(self.locale, "Auto-approved"));
                            batch.push(self.dispatch_prompt(approve_text, Vec::new()));
                        } else {
                            self.pending_approval_convs.insert(conv_id.clone());
                        }
                    } else {
                        self.pending_approval_convs.insert(conv_id.clone());
                    }
                } else {
                    self.pending_approval_convs.remove(&conv_id);
                }
                if std::mem::take(&mut self.manual_refresh_pending) {
                    batch.push(self.refresh_active_conversation(true));
                }
                Task::batch(batch)
            }
            Message::TurnsLoaded(seq, conv_id, Err(e)) => {
                if seq == self.conv_load_seq
                    && self.active_conv_id.as_deref() == Some(conv_id.as_str())
                {
                    self.loading_history = false;
                    self.refreshing_conversation = false;
                    self.manual_refresh_in_flight = false;
                    self.preserve_scroll_on_turns_load = false;
                    self.error_banner = Some(format!(
                        "{}: {e}",
                        t(self.locale, "Failed to load conversation history")
                    ));
                }
                Task::none()
            }
            Message::StartRename(conv_id, current_title) => {
                self.conv_menu_target = None;
                self.conv_menu_notebook_sub = false;
                self.header_conv_menu_open = false;
                self.renaming_conv_id = Some(conv_id);
                self.rename_draft = current_title;
                Task::none()
            }
            Message::RenameDraftChanged(val) => {
                self.rename_draft = val;
                Task::none()
            }
            Message::CancelRename => {
                self.renaming_conv_id = None;
                self.rename_draft.clear();
                Task::none()
            }
            Message::SubmitRename => {
                let Some(conv_id) = self.renaming_conv_id.take() else {
                    return Task::none();
                };
                let title = self.rename_draft.trim().to_string();
                self.rename_draft.clear();
                if title.is_empty() {
                    return Task::none();
                }
                Task::perform(
                    ipc::rename_conversation(conv_id, title),
                    Message::ConversationRenamed,
                )
            }
            Message::ConversationRenamed(Ok((conv_id, new_title))) => {
                for c in &mut self.conversations {
                    if c.conversation_id == conv_id {
                        c.title = new_title.clone();
                    }
                }
                if self.active_conv_id.as_deref() == Some(conv_id.as_str()) {
                    self.active_title = new_title;
                }
                self.show_toast(t(self.locale, "Conversation renamed"));
                Task::none()
            }
            Message::ConversationRenamed(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to rename chat")
                ));
                Task::none()
            }
            Message::TogglePinConversation(conv_id, next_pinned) => {
                self.conv_menu_target = None;
                self.header_conv_menu_open = false;
                Task::perform(
                    ipc::pin_conversation(conv_id, next_pinned),
                    Message::ConversationPinned,
                )
            }
            Message::ConversationPinned(Ok((conv_id, pinned))) => {
                for c in &mut self.conversations {
                    if c.conversation_id == conv_id {
                        c.pinned = pinned;
                    }
                }
                self.conversations.sort_by(|a, b| {
                    b.pinned
                        .cmp(&a.pinned)
                        .then_with(|| b.timestamp_unix.cmp(&a.timestamp_unix))
                });
                self.show_toast(t(
                    self.locale,
                    if pinned {
                        "Conversation pinned"
                    } else {
                        "Conversation unpinned"
                    },
                ));
                Task::none()
            }
            Message::ConversationPinned(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to update pin status")
                ));
                Task::none()
            }
            Message::ToggleUnreadConversation(conv_id, unread) => {
                self.conv_menu_target = None;
                self.header_conv_menu_open = false;
                Task::perform(
                    ipc::mark_conversation_unread(conv_id, unread),
                    Message::ConversationUnreadUpdated,
                )
            }
            Message::ConversationUnreadUpdated(Ok((conv_id, unread))) => {
                for c in &mut self.conversations {
                    if c.conversation_id == conv_id {
                        c.has_unread = unread;
                    }
                }
                self.show_toast(t(
                    self.locale,
                    if unread {
                        "Marked as unread"
                    } else {
                        "Marked as read"
                    },
                ));
                Task::none()
            }
            Message::ConversationUnreadUpdated(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to update read status")
                ));
                Task::none()
            }

            other => {
                unhandled = Some(other);
                Task::none()
            }
        }
        })();
        match unhandled {
            Some(m) => Err(m),
            None => Ok(task),
        }
    }
}
