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
    pub(super) fn update_mentions_conv(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::CloseMentionMenu => {
                self.mention_query = None;
                Task::none()
            }
            Message::ConversationsLoaded(Ok(res)) => {
                self.conv_list_seq = self.conv_list_seq.wrapping_add(1);
                self.conversations = res.conversations;
                self.conversations_loading = false;
                self.conversations_next_page_token =
                    (!res.next_page_token.is_empty()).then_some(res.next_page_token);
                self.loading_more_conversations = false;
                if let Some(banner) = &self.error_banner {
                    let conv_prefix = t(self.locale, "Failed to load conversations:");
                    if banner.starts_with(conv_prefix) {
                        self.error_banner = None;
                    }
                }
                let mut bind_tasks: Vec<Task<Message>> = Vec::new();
                if !self.subagent_ids_seeded {
                    for c in &self.conversations {
                        if c.is_subagent_conversation() {
                            self.known_subagent_ids.insert(c.conversation_id.clone());
                        }
                    }
                    self.subagent_ids_seeded = true;
                } else {
                    let dev = self
                        .selected_target_device()
                        .map(|d| (d.device_id.clone(), d.device_name.clone()));
                    let bind_prompt = t(
                        self.locale,
                        "Local PC tools are now connected. Please continue with the task.",
                    )
                    .to_string();
                    let (mode_category, mode_variant_id) = match self.selected_model() {
                        Some(m) => (m.mode_category, m.id.clone()),
                        None => (0, String::new()),
                    };
                    for c in &self.conversations {
                        if c.is_subagent_conversation()
                            && self.known_subagent_ids.insert(c.conversation_id.clone())
                            && self.auto_bind_subagents_to_pc
                            && (c.in_progress || c.is_state_running())
                            && let Some((dev_id, dev_name)) = dev.clone()
                        {
                            let req = ChatStreamRequest {
                                text: bind_prompt.clone(), quoted_text: String::new(),
                                conversation_id: c.conversation_id.clone(),
                                parent_request_id: String::new(),
                                parent_response_id: String::new(),
                                temporary: false,
                                bot_id: String::new(),
                                project_id: String::new(),
                                mode_category,
                                mode_variant_id: mode_variant_id.clone(),
                                skip_thinking: false,
                                thinking_level: self.thinking_level,
                                feature_mode: 0,
                                personal_intelligence: self.personal_intelligence,
                                agent_task: true,
                                agent_direct_message: false,
                                target_device_id: dev_id,
                                target_device_name: dev_name,
                                file_paths: Vec::new(),
                                fast_computer_use: false,
                            };
                            bind_tasks.push(Task::perform(
                                ipc::trigger_chat_turn_background(req),
                                Message::SubagentPCBindDone,
                            ));
                        }
                    }
                }
                // Keep pending_approval_convs & probed_waiting_convs synced with server state.
                let waiting_keys: HashSet<(String, i64)> = self
                    .conversations
                    .iter()
                    .filter(|c| c.is_state_waiting_for_user())
                    .map(|c| (c.conversation_id.clone(), c.timestamp_unix))
                    .collect();
                self.probed_waiting_convs
                    .retain(|k| waiting_keys.contains(k));
                for c in &self.conversations {
                    let is_running = c.in_progress || c.is_state_running();
                    let is_bg_tracked = self
                        .bg_streams
                        .values()
                        .any(|bg| bg.conv_id.as_deref() == Some(c.conversation_id.as_str()));
                    if is_running {
                        self.pending_approval_convs.remove(&c.conversation_id);
                        if self.chat_notify.is_enabled(&c.conversation_id) {
                            self.chat_notify
                                .observed_running
                                .insert(c.conversation_id.clone());
                        }
                    } else if self.chat_notify.observed_running.contains(&c.conversation_id)
                        && !is_bg_tracked
                        && !c.is_state_waiting_for_user()
                        && !(self.active_conv_id.as_deref() == Some(c.conversation_id.as_str())
                            && self.is_streaming)
                    {
                        self.chat_notify.notify_chat_finished(
                            &c.conversation_id,
                            &c.title,
                            self.locale,
                        );
                    }
                    if c.is_state_waiting_for_user() && !is_bg_tracked {
                        let dedup = format!("poll:{}", c.timestamp_unix);
                        self.chat_notify.notify_approval_needed(
                            &c.conversation_id,
                            &c.title,
                            &dedup,
                            self.auto_approve_confirmations,
                            self.locale,
                        );
                    }
                }
                let live_ids: HashSet<&str> = self
                    .conversations
                    .iter()
                    .map(|c| c.conversation_id.as_str())
                    .collect();
                self.chat_notify
                    .observed_running
                    .retain(|cid| live_ids.contains(cid.as_str()));
                if self.auto_approve_confirmations {
                    for c in &self.conversations {
                        if c.is_state_waiting_for_user()
                            && self.active_conv_id.as_deref() != Some(c.conversation_id.as_str())
                            && !self
                                .bg_streams
                                .values()
                                .any(|bg| bg.conv_id.as_deref() == Some(c.conversation_id.as_str()))
                            && self
                                .probed_waiting_convs
                                .insert((c.conversation_id.clone(), c.timestamp_unix))
                        {
                            let cid = c.conversation_id.clone();
                            bind_tasks.push(Task::perform(
                                ipc::list_turns(cid.clone(), 5),
                                move |res| Message::BackgroundApprovalProbeLoaded(cid, res),
                            ));
                        }
                    }
                }
                let queued_cids: Vec<String> = self
                    .queued
                    .by_conv
                    .keys()
                    .filter(|k| k.as_str() != queued_messages::NEW_CONV_QUEUE_KEY)
                    .cloned()
                    .collect();
                for cid in queued_cids {
                    bind_tasks.push(self.maybe_dispatch_next_queued(&cid));
                }
                if bind_tasks.is_empty() {
                    Task::none()
                } else {
                    Task::batch(bind_tasks)
                }
            }
            Message::ConversationsLoaded(Err(e)) => {
                self.conversations_loading = false;
                self.loading_more_conversations = false;
                if ipc::is_tos_required_error(&e) {
                    return self.trigger_tos_modal();
                }
                if ipc::is_auth_required_error(&e) {
                    self.error_banner = Some(
                        t(self.locale, "You are not signed in to this account. Open Settings → Accounts & Sessions and click Sign in.")
                        .to_string(),
                    );
                    return Task::none();
                }
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to load conversations")
                ));
                Task::none()
            }
            Message::TosLoaded(Ok(res)) => {
                self.tos_loading = false;
                self.tos_data = Some(res);
                self.tos_error = None;
                Task::none()
            }
            Message::TosLoaded(Err(e)) => {
                self.tos_loading = false;
                self.tos_error = Some(e);
                Task::none()
            }
            Message::ReloadTos => {
                if self.tos_loading {
                    return Task::none();
                }
                self.tos_loading = true;
                self.tos_error = None;
                Task::perform(ipc::get_terms_of_service(), Message::TosLoaded)
            }
            Message::AcceptTos => {
                if self.tos_accepting {
                    return Task::none();
                }
                self.tos_accepting = true;
                self.tos_error = None;
                let (ver, ver_no) = self
                    .tos_data
                    .as_ref()
                    .map(|d| (d.tos_version, d.tos_version_no))
                    .unwrap_or((0, 0));
                Task::perform(
                    ipc::accept_terms_of_service(ver, ver_no),
                    Message::TosAccepted,
                )
            }
            Message::TosAccepted(Ok(())) => {
                self.tos_accepting = false;
                self.tos_modal_open = false;
                self.tos_error = None;
                self.error_banner = None;
                self.reload_conversations()
            }
            Message::TosAccepted(Err(e)) => {
                self.tos_accepting = false;
                self.tos_error = Some(format!("{}: {e}", t(self.locale, "Failed to accept Terms of Service")));
                Task::none()
            }
            Message::DismissTosModal => {
                if !self.tos_accepting {
                    self.tos_modal_open = false;
                }
                Task::none()
            }
            Message::LoadMoreConversations => {
                if self.loading_more_conversations {
                    return Task::none();
                }
                let Some(token) = self.conversations_next_page_token.clone() else {
                    return Task::none();
                };
                let seq = self.conv_list_seq;
                self.loading_more_conversations = true;
                Task::perform(ipc::list_conversations_page(60, token), move |res| {
                    Message::MoreConversationsLoaded(seq, res)
                })
            }
            Message::MoreConversationsLoaded(seq, Ok(res)) => {
                if seq != self.conv_list_seq {
                    return Task::none();
                }
                self.loading_more_conversations = false;
                let existing: HashSet<String> = self
                    .conversations
                    .iter()
                    .map(|c| c.conversation_id.clone())
                    .collect();
                for c in res.conversations {
                    if !existing.contains(&c.conversation_id) {
                        self.conversations.push(c);
                    }
                }
                self.conversations_next_page_token =
                    (!res.next_page_token.is_empty()).then_some(res.next_page_token);
                Task::none()
            }
            Message::MoreConversationsLoaded(seq, Err(e)) => {
                if seq != self.conv_list_seq {
                    return Task::none();
                }
                self.loading_more_conversations = false;
                if ipc::is_tos_required_error(&e) {
                    return self.trigger_tos_modal();
                }
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to load older chats")
                ));
                Task::none()
            }
            Message::OpenAgentMonothread => {
                self.model_menu_open = false;
                self.search_modal_open = false;
                self.temporary_chat = false;
                let existing_id = self.monothread_conv_id.clone().unwrap_or_default();
                self.reset_chat_state(true);
                self.active_conv_is_monothread = true;
                self.active_conv_is_agent = true;
                self.active_title = t(self.locale, "Agent").to_string();
                self.composer_mode = ComposerMode::Task;
                self.loading_history = true;
                if !existing_id.is_empty() {
                    self.active_conv_id = Some(existing_id.clone());
                }
                let seq = self.conv_load_seq;
                Task::batch([
                    Task::perform(
                        ipc::get_agent_monothread(existing_id, 30, String::new()),
                        move |res| Message::AgentMonothreadLoaded(seq, res.map(Box::new)),
                    ),
                    Task::perform(ipc::list_agent_runs(false), Message::AgentRunsLoaded),
                ])
            }
            Message::AgentMonothreadLoaded(seq, Ok(mono)) => {
                let mono = *mono;
                if seq != self.conv_load_seq || !self.active_conv_is_monothread {
                    if seq == self.conv_load_seq {
                        self.refreshing_conversation = false;
                        self.preserve_scroll_on_turns_load = false;
                    }
                    return Task::none();
                }
                let conv_id = mono.conversation_id.clone();
                if !conv_id.is_empty() {
                    self.active_conv_id = Some(conv_id.clone());
                    self.monothread_conv_id = Some(conv_id.clone());
                }
                self.monothread_topic_clusters = mono.topic_clusters;
                self.update_inner(Message::TurnsLoaded(
                    seq,
                    conv_id,
                    Ok(ListTurnsResponse { turns: mono.turns }),
                ))
            }
            Message::AgentMonothreadLoaded(seq, Err(e)) => {
                if seq == self.conv_load_seq && self.active_conv_is_monothread {
                    self.loading_history = false;
                    self.refreshing_conversation = false;
                    self.manual_refresh_in_flight = false;
                    self.preserve_scroll_on_turns_load = false;
                    self.error_banner = Some(format!(
                        "{}: {e}",
                        t(self.locale, "Failed to load Agent conversation")
                    ));
                    if std::mem::take(&mut self.manual_refresh_pending) {
                        return self.refresh_active_conversation(true);
                    }
                }
                Task::none()
            }
            Message::AgentRunsLoaded(Ok(runs)) => {
                self.agent_runs = runs;
                Task::none()
            }
            Message::AgentRunsLoaded(Err(_)) => {
                // Silently ignore accounts without Vega facade enabled and keep using the Monothread agent conversation.
                self.agent_runs.clear();
                Task::none()
            }
            Message::ToggleAgentRunsPanel => {
                self.agent_runs_open = !self.agent_runs_open;
                Task::none()
            }
            Message::ApplyAgentTaskAction {
                task_id,
                run_id,
                revision,
                action,
            } => Task::perform(
                ipc::apply_agent_task_action(VegaTaskActionRequest {
                    task_id,
                    run_id,
                    expected_revision: revision,
                    action,
                    ..Default::default()
                }),
                |res| Message::AgentTaskActionApplied(res.map(Box::new)),
            ),
            Message::AgentTaskActionApplied(Ok(_)) => {
                Task::perform(ipc::list_agent_runs(true), Message::AgentRunsLoaded)
            }
            Message::AgentTaskActionApplied(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to update agent task")
                ));
                Task::none()
            }
            Message::NewChat => {
                self.model_menu_open = false;
                self.reset_chat_state(true);
                self.apply_start_mode();
                Task::none()
            }
            Message::SelectSearchHit(conv_id, title, request_id) => {
                let task = self.update(Message::SelectConversation(conv_id, title));
                self.pending_scroll_request_id = (!request_id.is_empty()).then_some(request_id);
                task
            }
            Message::SelectConversation(conv_id, title) => {
                self.model_menu_open = false;
                self.search_modal_open = false;
                self.temporary_chat = false;
                self.reset_chat_state(true);
                self.active_conv_id = Some(conv_id.clone());
                self.active_title = title;
                self.loading_history = true;

                let mut is_agent = false;
                let mut was_unread = false;
                for c in &mut self.conversations {
                    if c.conversation_id == conv_id {
                        if c.has_unread {
                            was_unread = true;
                        }
                        c.has_unread = false;
                        is_agent = c.is_agent_chat;
                    }
                }
                // Keep Task mode active when switching to an agent/task conversation so the remote PC link stays intact.
                self.active_conv_is_agent = is_agent;
                self.composer_mode = if is_agent {
                    ComposerMode::Task
                } else {
                    ComposerMode::Chat
                };

                let seq = self.conv_load_seq;
                let id_for_cb = conv_id.clone();
                let load_task = Task::perform(ipc::list_turns(conv_id.clone(), 50), move |res| {
                    Message::TurnsLoaded(seq, id_for_cb, res)
                });
                let gseq = self.goals.next_req_seq(&conv_id);
                let mut batch = vec![
                    load_task,
                    Task::perform(
                        ipc_inspector::list_conversation_tasks(conv_id.clone()),
                        Message::ConversationTasksLoaded,
                    ),
                    Task::perform(
                        ipc_inspector::get_conversation_goals(conv_id.clone()),
                        move |r| Message::GoalsLoaded(gseq, r),
                    ),
                    Task::perform(
                        ipc_inspector::get_conversation_diffs(conv_id.clone()),
                        Message::ConversationDiffsLoaded,
                    ),
                ];
                if was_unread {
                    let sync_cid = conv_id.clone();
                    batch.push(Task::perform(
                        ipc::mark_conversation_unread(conv_id, false),
                        move |res| Message::ConversationUnreadSynced(sync_cid, res),
                    ));
                }
                Task::batch(batch)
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
