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
    pub(super) fn update_goals_queue(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::DeleteGoalItem(item_id) => {
                let Some(cid) = self.active_conv_id.clone() else {
                    return Task::none();
                };
                let gseq = self.goals.next_req_seq(&cid);
                let state = self.goals.ensure_mut(&cid);
                state.items.retain(|i| i.id != item_id);
                let snapshot = state.clone();
                Task::perform(
                    ipc_inspector::put_conversation_goals(cid, snapshot),
                    move |r| Message::GoalsLoaded(gseq, r),
                )
            }
            Message::ToggleGoalAutoContinue => {
                let Some(cid) = self.active_conv_id.clone() else {
                    return Task::none();
                };
                let gseq = self.goals.next_req_seq(&cid);
                let state = self.goals.ensure_mut(&cid);
                state.auto_continue = !state.auto_continue;
                if state.auto_continue {
                    if state.max_auto_turns <= 0 {
                        state.max_auto_turns = goals_panel::DEFAULT_MAX_AUTO_TURNS;
                    }
                    state.auto_turns_used = 0;
                }
                let snapshot = state.clone();
                Task::perform(
                    ipc_inspector::put_conversation_goals(cid, snapshot),
                    move |r| Message::GoalsLoaded(gseq, r),
                )
            }
            Message::ToggleGoalLoopPause => {
                if let Some(cid) = self.active_conv_id.clone() {
                    self.goals.toggle_pause(&cid);
                }
                Task::none()
            }
            Message::GoalsLoaded(seq, Ok((cid, st))) => {
                if !self.goals.is_latest_seq(&cid, seq) {
                    return Task::none();
                }
                if self.active_conv_id.as_deref() == Some(cid.as_str())
                    && !self.goals.editor_open
                {
                    self.goals.main_goal_draft = st.main_goal.clone();
                }
                self.goals.by_conv.insert(cid, st);
                Task::none()
            }
            Message::GoalsLoaded(_, Err(_)) => Task::none(),
            Message::ConversationTasksLoaded(Ok((cid, tasks))) => {
                self.inspector.tasks_by_conv.insert(cid, tasks);
                Task::none()
            }
            Message::ConversationTasksLoaded(Err(_)) => Task::none(),
            Message::TaskOutputLoaded(Ok(resp)) => {
                self.inspector
                    .task_outputs
                    .insert(resp.task.id.clone(), (resp.task, resp.lines));
                Task::none()
            }
            Message::TaskOutputLoaded(Err(_)) => Task::none(),
            Message::CancelBackgroundTask(task_id) => Task::perform(
                ipc_inspector::cancel_task(task_id),
                Message::TaskCancelled,
            ),
            Message::TaskCancelled(Ok(task_id)) => Task::perform(
                ipc_inspector::get_task_output(task_id),
                Message::TaskOutputLoaded,
            ),
            Message::TaskCancelled(Err(err)) => {
                self.show_toast(err);
                Task::none()
            }
            Message::ConversationDiffsLoaded(Ok((cid, diffs))) => {
                self.inspector.diffs_by_conv.insert(cid, diffs);
                Task::none()
            }
            Message::ConversationDiffsLoaded(Err(_)) => Task::none(),
            Message::ToggleBgTasksPopover => {
                self.inspector.tasks_popover_open = !self.inspector.tasks_popover_open;
                Task::none()
            }
            Message::ToggleChangedFilesList => {
                self.inspector.files_list_expanded = !self.inspector.files_list_expanded;
                Task::none()
            }
            Message::OpenInspectorTask(task_id) => {
                let keep_bottom = !self.chat_scrolled_up;
                self.inspector.open_task(task_id.clone());
                let mut tasks = vec![Task::perform(
                    ipc_inspector::get_task_output(task_id),
                    Message::TaskOutputLoaded,
                )];
                if keep_bottom {
                    tasks.push(Self::scroll_to_bottom());
                }
                Task::batch(tasks)
            }
            Message::OpenInspectorFileDiff(file_path) => {
                let keep_bottom = !self.chat_scrolled_up;
                self.inspector.open_file_diff(file_path);
                let mut tasks = Vec::new();
                if let Some(cid) = self.active_conv_id.clone() {
                    tasks.push(Task::perform(
                        ipc_inspector::get_conversation_diffs(cid),
                        Message::ConversationDiffsLoaded,
                    ));
                }
                if keep_bottom {
                    tasks.push(Self::scroll_to_bottom());
                }
                Task::batch(tasks)
            }
            Message::OpenInspectorReviewAll => {
                let keep_bottom = !self.chat_scrolled_up;
                self.inspector.open_review_all();
                let mut tasks = Vec::new();
                if let Some(cid) = self.active_conv_id.clone() {
                    tasks.push(Task::perform(
                        ipc_inspector::get_conversation_diffs(cid),
                        Message::ConversationDiffsLoaded,
                    ));
                }
                if keep_bottom {
                    tasks.push(Self::scroll_to_bottom());
                }
                Task::batch(tasks)
            }
            Message::CloseInspectorPanel => {
                let keep_bottom = !self.chat_scrolled_up;
                self.inspector.close();
                self.inspector_resizing = false;
                self.inspector_resize_hovered = false;
                if keep_bottom {
                    Self::scroll_to_bottom()
                } else {
                    Task::none()
                }
            }
            Message::ToggleInspectorCommand => {
                self.inspector.command_expanded = !self.inspector.command_expanded;
                Task::none()
            }
            Message::ExpandDiffGap(path, gap_idx, step) => {
                self.inspector.expand_gap(path, gap_idx, step);
                Task::none()
            }
            Message::ShowMoreDiffLines(path, step) => {
                self.inspector.show_more_diff_lines(path, step);
                Task::none()
            }
            Message::StartInspectorResize => {
                if self.inspector.open {
                    self.inspector_resizing = true;
                }
                Task::none()
            }
            Message::InspectorResizeHover(hovered) => {
                self.inspector_resize_hovered = hovered;
                Task::none()
            }
            Message::ResetInspectorWidth => {
                self.inspector_resizing = false;
                self.inspector_width = inspector_panel::INSPECTOR_PANEL_WIDTH;
                Task::none()
            }
            Message::InspectorResizeEvent(ev) => match ev {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    if self.inspector_resizing {
                        let sidebar_used = if self.sidebar_open {
                            self.sidebar_width + 6.0
                        } else {
                            0.0
                        };
                        let max_w = (self.window_width - sidebar_used - 300.0).max(320.0);
                        let desired = (self.window_width - position.x).round();
                        self.inspector_width = desired.clamp(320.0, max_w);
                    }
                    Task::none()
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Window(window::Event::Unfocused) => {
                    self.inspector_resizing = false;
                    Task::none()
                }
                _ => Task::none(),
            },
            Message::SendQueuedNow(conv_key, id) => {
                let Some(item) = self.queued.remove(&conv_key, id) else {
                    return Task::none();
                };
                let prompt = item.raw_text.clone();
                let files = item.file_paths.clone();
                if prompt.trim().is_empty() && files.is_empty() {
                    return Task::none();
                }
                let is_active_here = self.active_queue_key() == conv_key;
                if is_active_here && !self.is_streaming {
                    self.active_section = ActiveSection::Chat;
                    self.dispatch_prompt_with_quote(prompt, files, item.reply_quote)
                } else if conv_key != queued_messages::NEW_CONV_QUEUE_KEY {
                    let (is_agent, bot_id, project_id) = self
                        .conversations
                        .iter()
                        .find(|c| c.conversation_id == conv_key)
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
                        .get(&conv_key)
                        .cloned()
                        .unwrap_or_default();
                    self.dispatch_background_prompt(
                        conv_key,
                        parent_req,
                        parent_resp,
                        prompt,
                        files,
                        is_agent,
                        false,
                        bot_id,
                        project_id,
                    )
                } else {
                    Task::none()
                }
            }
            Message::StartEditQueued(conv_key, id) => {
                self.queued.start_edit(&conv_key, id);
                Task::none()
            }
            Message::EditQueuedChanged(val) => {
                if let Some((_, _, ref mut draft)) = self.queued.editing {
                    *draft = val;
                }
                Task::none()
            }
            Message::SaveEditQueued => {
                self.queued.save_edit();
                Task::none()
            }
            Message::CancelEditQueued => {
                self.queued.cancel_edit();
                Task::none()
            }
            Message::DeleteQueued(conv_key, id) => {
                self.queued.remove(&conv_key, id);
                Task::none()
            }
            Message::RegenerateLast => {
                if self.is_streaming {
                    return Task::none();
                }
                if self.messages.last().is_some_and(|m| m.role == Role::Model) {
                    let removed_idx = self.messages.len() - 1;
                    self.messages.pop();
                    self.message_feedback.remove(&removed_idx);
                }
                let last_user = if self.messages.last().is_some_and(|m| m.role == Role::User) {
                    self.messages
                        .pop()
                        .map(|m| (m.raw_text, m.attachment_paths))
                } else {
                    self.messages
                        .iter()
                        .rev()
                        .find(|m| m.role == Role::User)
                        .map(|m| (m.raw_text.clone(), m.attachment_paths.clone()))
                };
                if let Some(prev_model) = self.messages.iter().rev().find(|m| m.role == Role::Model) {
                    self.parent_request_id = prev_model.request_id.clone();
                    self.parent_response_id = prev_model.response_id.clone();
                } else {
                    self.parent_request_id.clear();
                    self.parent_response_id.clear();
                }
                if let Some((prompt, attachment_paths)) = last_user {
                    let existing_files: Vec<PathBuf> = attachment_paths
                        .into_iter()
                        .filter(|p| p.is_file())
                        .collect();
                    return self.dispatch_prompt(prompt, existing_files);
                }
                Task::none()
            }
            Message::StreamReparseDue => {
                if !(self.is_streaming && self.stream_markdown_dirty) {
                    return Task::none();
                }
                self.flush_dirty_stream_markdown();
                self.last_stream_reparse = Some(Instant::now());
                if self.chat_scrolled_up {
                    Task::none()
                } else {
                    self.last_stream_scroll = Some(Instant::now());
                    Self::scroll_to_bottom()
                }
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
