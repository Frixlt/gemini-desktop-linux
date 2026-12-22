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
    pub(super) fn update_stream_ctrl(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::AbortStream => {
                if self.is_streaming {
                    self.cancel_active_stream();
                    self.flush_dirty_stream_markdown();
                    if let Some(last) = self.messages.last_mut()
                        && last.role == Role::Model
                    {
                        last.aborted = true;
                    }
                    if let Some(conv_id) = self.active_conv_id.clone()
                        && !self.streaming_req_id.is_empty()
                    {
                        let req_id = std::mem::take(&mut self.streaming_req_id);
                        return Task::perform(
                            ipc::abort_generation(conv_id, req_id),
                            Message::AbortFinished,
                        );
                    }
                    self.show_toast(t(self.locale, "Generation stopped"));
                    return Task::none();
                }
                if let Some(active_cid) = self.active_conv_id.clone() {
                    let target_seq = self
                        .bg_streams
                        .iter()
                        .find(|(_, bg)| bg.conv_id.as_deref() == Some(active_cid.as_str()))
                        .map(|(&k, _)| k);
                    if let Some(seq) = target_seq
                        && let Some(bg) = self.bg_streams.remove(&seq)
                    {
                        bg.handle.abort();
                        for path in bg.temp_files {
                            capture::remove_managed_media_file(&path);
                        }
                        for c in &mut self.conversations {
                            if c.conversation_id == active_cid {
                                c.in_progress = false;
                            }
                        }
                        if !bg.req_id.is_empty() {
                            return Task::perform(
                                ipc::abort_generation(active_cid, bg.req_id),
                                Message::AbortFinished,
                            );
                        }
                        self.show_toast(t(self.locale, "Generation stopped"));
                    }
                }
                Task::none()
            }
            Message::AbortFinished(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Stop request warning")
                ));
                Task::none()
            }
            Message::AbortFinished(Ok(())) => {
                self.show_toast(t(self.locale, "Generation stopped"));
                Task::none()
            }
            Message::CopyText(content) => {
                self.show_toast(t(self.locale, "Copied to clipboard"));
                clipboard::write(content)
            }
            Message::CopyToolOutput(msg_idx, tool_idx) => {
                if let Some(out) = self
                    .messages
                    .get(msg_idx)
                    .and_then(|m| m.tool_activities.get(tool_idx))
                    .map(|a| a.output.clone())
                    && !out.is_empty()
                {
                    self.show_toast(t(self.locale, "Copied to clipboard"));
                    clipboard::write(out)
                } else {
                    Task::none()
                }
            }
            Message::CopyToolCommand(msg_idx, tool_idx) => {
                if let Some(cmd) = self
                    .messages
                    .get(msg_idx)
                    .and_then(|m| m.tool_activities.get(tool_idx))
                    .map(|a| {
                        if !a.command.is_empty() {
                            a.command.clone()
                        } else if !a.detail.is_empty() {
                            a.detail.clone()
                        } else if !a.explanation.is_empty() {
                            a.explanation.clone()
                        } else if !a.summary.is_empty() {
                            a.summary.clone()
                        } else {
                            a.action.clone()
                        }
                    })
                    && !cmd.is_empty()
                {
                    self.show_toast(t(self.locale, "Copied to clipboard"));
                    clipboard::write(cmd)
                } else {
                    Task::none()
                }
            }
            Message::CopyConfirmationCommand(msg_idx) => {
                if let Some(cmd) = self
                    .messages
                    .get(msg_idx)
                    .and_then(|m| m.confirmation_request.as_ref())
                    .map(|c| c.command.clone())
                    && !cmd.is_empty()
                {
                    self.show_toast(t(self.locale, "Copied to clipboard"));
                    clipboard::write(cmd)
                } else {
                    Task::none()
                }
            }
            Message::CopyChatItem(idx) => {
                if let Some(msg) = self.messages.get(idx) {
                    let content = msg.raw_text.clone();
                    self.show_toast(t(self.locale, "Copied to clipboard"));
                    clipboard::write(content)
                } else {
                    Task::none()
                }
            }
            Message::CopyCanvasPreview => {
                if let Some(preview) = &self.canvas_preview {
                    let content = preview.artifact.content.clone();
                    self.show_toast(t(self.locale, "Copied to clipboard"));
                    clipboard::write(content)
                } else {
                    Task::none()
                }
            }
            Message::CopyMarkdownTable(target, block_idx) => {
                let parsed = match target {
                    markdown_view::CopyTarget::Message(msg_idx) => {
                        self.messages.get(msg_idx).map(|m| &m.markdown)
                    }
                    markdown_view::CopyTarget::CanvasPreview => self
                        .canvas_preview
                        .as_ref()
                        .and_then(|p| p.parsed_markdown.as_ref()),
                    markdown_view::CopyTarget::SwarmBoard(seq) => {
                        self.swarm.parsed_board_markdown(seq)
                    }
                };
                if let Some(raw) = parsed.and_then(|p| p.table_raw_markdown(block_idx)) {
                    let content = raw.to_string();
                    self.show_toast(t(self.locale, "Copied to clipboard"));
                    clipboard::write(content)
                } else {
                    Task::none()
                }
            }
            Message::CopyMarkdownCode(target, block_idx, code_idx) => {
                let parsed = match target {
                    markdown_view::CopyTarget::Message(msg_idx) => {
                        self.messages.get(msg_idx).map(|m| &m.markdown)
                    }
                    markdown_view::CopyTarget::CanvasPreview => self
                        .canvas_preview
                        .as_ref()
                        .and_then(|p| p.parsed_markdown.as_ref()),
                    markdown_view::CopyTarget::SwarmBoard(seq) => {
                        self.swarm.parsed_board_markdown(seq)
                    }
                };
                if let Some(code) = parsed.and_then(|p| p.code_block_text(block_idx, code_idx)) {
                    let content = code.to_string();
                    self.show_toast(t(self.locale, "Copied to clipboard"));
                    clipboard::write(content)
                } else {
                    Task::none()
                }
            }
            Message::LinkClicked(url) => {
                if let Some(path) = resolve_local_file_link(&url) {
                    if capture::is_image_file(&path) {
                        let key = markdown_view::local_image_cache_key(&path);
                        let title = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("image")
                            .to_string();
                        self.image_preview = Some(ImagePreviewState {
                            cache_key: key.clone(),
                            title,
                            source_url: url,
                            zoom: 1.0,
                        });
                        if !self.library_image_cache.contains_key(&key)
                            && self.inflight_image_keys.insert(key.clone())
                        {
                            return Task::perform(
                                async move {
                                    tokio::task::spawn_blocking(move || std::fs::read(&path))
                                        .await
                                        .map_err(|e| format!("Failed to read local image: {e}"))?
                                        .map_err(|e| format!("Failed to read local image: {e}"))
                                },
                                move |r| Message::LibraryImageLoaded(key, r),
                            );
                        }
                        return Task::none();
                    }
                    if let Err(e) = spawn_xdg_open(&path) {
                        self.error_banner = Some(e);
                    }
                    return Task::none();
                }
                if !open_safe_external_url(&url) {
                    self.show_toast(t(self.locale, "Blocked unsupported link scheme"));
                }
                Task::none()
            }
            Message::OpenExternalUrl(url) => {
                if let Some(path) = resolve_local_file_link(&url) {
                    if let Err(e) = spawn_xdg_open(&path) {
                        self.error_banner = Some(e);
                    }
                    return Task::none();
                }
                if !open_safe_external_url(&url) {
                    self.show_toast(t(self.locale, "Blocked unsupported link scheme"));
                }
                Task::none()
            }
            Message::OpenLocalFile(path) => {
                if !path.is_absolute() || !path.exists() {
                    self.show_toast(t(self.locale, "Blocked unsupported link scheme"));
                    return Task::none();
                }
                if let Err(e) = spawn_xdg_open(&path) {
                    self.error_banner = Some(e);
                }
                Task::none()
            }
            Message::ShowInFolder(path) => {
                if path.is_absolute() && (path.exists() || path.parent().is_some_and(|p| p.exists())) {
                    show_path_in_folder(path);
                } else {
                    self.show_toast(t(self.locale, "Blocked unsupported link scheme"));
                }
                Task::none()
            }
            Message::CopyLocalPath(path) => {
                let s = path.display().to_string();
                self.show_toast(t(self.locale, "Path copied"));
                clipboard::write(s)
            }
            Message::SendFollowUp(idx) => {
                if self.is_streaming {
                    return Task::none();
                }
                let query = self
                    .messages
                    .get(idx)
                    .and_then(|m| m.follow_up.as_ref())
                    .map(|fu| {
                        if fu.query.trim().is_empty() {
                            fu.label.clone()
                        } else {
                            fu.query.clone()
                        }
                    })
                    .unwrap_or_default();
                if query.trim().is_empty() {
                    return Task::none();
                }
                self.dispatch_prompt(query, Vec::new())
            }
            Message::SendElicitation(msg_idx, item_idx) => {
                if self.is_streaming {
                    return Task::none();
                }
                let query = self
                    .messages
                    .get(msg_idx)
                    .and_then(|m| m.elicitations.as_ref())
                    .and_then(|g| g.items.get(item_idx))
                    .map(|it| {
                        if it.query.trim().is_empty() {
                            it.label.clone()
                        } else {
                            it.query.clone()
                        }
                    })
                    .unwrap_or_default();
                if query.trim().is_empty() {
                    return Task::none();
                }
                self.dispatch_prompt(query, Vec::new())
            }
            Message::RespondToolConfirmation(approve) => {
                if self.is_streaming {
                    return Task::none();
                }
                let conf = self
                    .messages
                    .last()
                    .filter(|m| m.role == Role::Model)
                    .and_then(|m| m.confirmation_request.clone());
                let reply = if approve {
                    conf.as_ref()
                        .map(|c| c.approve_text.trim())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| t(self.locale, "Allow").to_string())
                } else {
                    conf.as_ref()
                        .map(|c| c.deny_text.trim())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| t(self.locale, "Deny").to_string())
                };
                let last_idx = self.messages.len().saturating_sub(1);
                let active_cid = self.active_conv_id.clone().unwrap_or_default();
                if let Some(last) = self.messages.last_mut().filter(|m| m.role == Role::Model) {
                    let resp_id = last.response_id.clone();
                    let req_id = last.request_id.clone();
                    if let Some(prev_conf) = last.confirmation_request.take() {
                        let dedup_key = Self::confirmation_dedup_key(
                            &active_cid,
                            &req_id,
                            &resp_id,
                            &prev_conf,
                            0,
                        );
                        self.auto_approved_response_ids.insert(dedup_key.clone());
                        self.last_cleared_confirmation =
                            Some((last_idx, dedup_key, prev_conf));
                    } else if !resp_id.is_empty() {
                        self.auto_approved_response_ids.insert(resp_id);
                    }
                }
                if let Some(cid) = self.active_conv_id.as_deref() {
                    self.pending_approval_convs.remove(cid);
                }
                self.dispatch_prompt(reply, Vec::new())
            }
            Message::BindSubagentToLocalPC => {
                if self.is_streaming {
                    return Task::none();
                }
                if self.selected_target_device().is_none() {
                    self.show_toast(t(self.locale, "No connected local PC"));
                    return Task::none();
                }
                self.active_conv_is_agent = true;
                self.composer_mode = ComposerMode::Task;
                self.show_toast(t(self.locale, "Connected to local PC"));
                let prompt = t(
                    self.locale,
                    "Local PC tools are now connected. Please continue with the task.",
                )
                .to_string();
                self.dispatch_prompt(prompt, Vec::new())
            }
            Message::SubagentPCBindDone(Ok(())) => {
                self.show_toast(t(self.locale, "Connected local PC to new subagent"));
                Task::none()
            }
            Message::SubagentPCBindDone(Err(e)) => {
                eprintln!("subagent auto-bind failed: {e}");
                Task::none()
            }
            Message::BackgroundApprovalProbeLoaded(cid, Ok(resp)) => {
                if let Some(last) = resp.turns.last()
                    && (!last.request_id.is_empty() || !last.response_id.is_empty())
                {
                    self.last_turn_ids.insert(
                        cid.clone(),
                        (last.request_id.clone(), last.response_id.clone()),
                    );
                }
                if let Some(last) = resp.turns.last()
                    && let Some(conf) = last.confirmation_request.clone()
                {
                    let is_busy_here = self
                        .bg_streams
                        .values()
                        .any(|bg| bg.conv_id.as_deref() == Some(cid.as_str()))
                        || (self.is_streaming
                            && self.active_conv_id.as_deref() == Some(cid.as_str()));
                    if self.auto_approve_confirmations && !is_busy_here {
                        let key = Self::confirmation_dedup_key(
                            &cid,
                            &last.request_id,
                            &last.response_id,
                            &conf,
                            last.model_text.len(),
                        );
                        if self.auto_approved_response_ids.insert(key) {
                            let approve_text = if conf.approve_text.trim().is_empty() {
                                t(self.locale, "Allow").to_string()
                            } else {
                                conf.approve_text
                            };
                            let (is_agent, bot_id, project_id) = self
                                .conversations
                                .iter()
                                .find(|c| c.conversation_id == cid)
                                .map(|c| {
                                    (
                                        c.is_agent_conversation(),
                                        c.bot_id.clone(),
                                        c.project_id.clone(),
                                    )
                                })
                                .unwrap_or((true, String::new(), String::new()));
                            self.pending_approval_convs.remove(&cid);
                            self.show_toast(t(self.locale, "Auto-approved"));
                            return self.dispatch_background_prompt(
                                cid,
                                last.request_id.clone(),
                                last.response_id.clone(),
                                approve_text,
                                Vec::new(),
                                is_agent,
                                false,
                                bot_id,
                                project_id,
                            );
                        }
                    }
                    self.pending_approval_convs.insert(cid);
                } else {
                    self.pending_approval_convs.remove(&cid);
                }
                Task::none()
            }
            Message::BackgroundApprovalProbeLoaded(cid, Err(_)) => {
                self.probed_waiting_convs.retain(|(id, _)| id != &cid);
                Task::none()
            }
            Message::DismissError => {
                self.error_banner = None;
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
