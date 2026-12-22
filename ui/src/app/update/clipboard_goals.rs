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
    pub(super) fn update_clipboard_goals(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::ClipboardTextPasted(None) => Task::none(),
            Message::ClipboardPlainTextPasted(Some(text)) => {
                if !text.is_empty() {
                    self.composer.perform(text_editor::Action::Edit(
                        text_editor::Edit::Paste(std::sync::Arc::new(text)),
                    ));
                    let current = self.composer.text();
                    self.composer_has_text = !current.trim().is_empty();
                    self.mention_query = extract_mention_query(&current);
                }
                Task::none()
            }
            Message::ClipboardPlainTextPasted(None) => Task::none(),
            Message::ClipboardPathOnlyRead(maybe_text) => {
                if let Some(text) = maybe_text {
                    let file_paths = extract_pasted_local_file_paths(&text);
                    if !file_paths.is_empty() {
                        let mut added = 0usize;
                        for path in file_paths {
                            if self.stage_attached_file(path) {
                                added += 1;
                            }
                        }
                        if added == 1 {
                            self.show_toast(match self.locale {
                                Locale::Ko => crate::i18n::t(Locale::Ko, "File attached").to_string(),
                                Locale::En => "Attached file".to_string(),
                                Locale::Ja => "ファイルを添付しました".to_string(),
                                Locale::Zh => "已附加文件".to_string(),
                                Locale::Ru => "Файл прикреплён".to_string(),
                            });
                        } else if added > 1 {
                            self.show_toast(match self.locale {
                                Locale::Ko => crate::i18n::ko_fmt1("files_attached", &added.to_string()),
                                Locale::En => format!("Attached {added} files"),
                                Locale::Ja => format!("ファイルを {added}件 添付しました"),
                                Locale::Zh => format!("已附加 {added} 个文件"),
                                Locale::Ru => format!("Прикреплено файлов: {added}"),
                            });
                        }
                        return Task::none();
                    }
                }
                self.show_toast(t(self.locale, "No image in clipboard"));
                Task::none()
            }
            Message::ToggleVoiceRecording => {
                if self.voice_stopping {
                    return Task::none();
                }
                if let Some(recorder) = self.voice_recorder.take() {
                    self.recording_seconds = 0;
                    self.voice_stopping = true;
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || recorder.stop())
                                .await
                                .map_err(|e| format!("Failed to stop voice recording: {e}"))?
                        },
                        Message::VoiceRecordStopped,
                    );
                } else {
                    match VoiceRecorder::start() {
                        Ok(rec) => {
                            self.voice_recorder = Some(rec);
                            self.recording_seconds = 0;
                            self.show_toast(t(self.locale, "Recording voice (click again to stop)"));
                        }
                        Err(e) => {
                            self.error_banner = Some(e);
                        }
                    }
                }
                Task::none()
            }
            Message::VoiceRecordStopped(Ok(wav_path)) => {
                self.voice_stopping = false;
                if self.stage_attached_file(wav_path) {
                    self.show_toast(t(self.locale, "Voice recording attached (analyzed on send)"));
                }
                Task::none()
            }
            Message::VoiceRecordStopped(Err(e)) => {
                self.voice_stopping = false;
                self.show_toast(e);
                Task::none()
            }
            Message::BrowserSettingsLoaded(Ok(settings)) => {
                self.browser_settings = settings;
                self.prev_browser_settings = None;
                Task::none()
            }
            Message::BrowserSettingsLoaded(Err(e)) => {
                if let Some(prev) = self.prev_browser_settings.take() {
                    self.browser_settings = prev;
                }
                self.show_toast(format!("{}: {e}", t(self.locale, "Failed")));
                Task::none()
            }
            Message::SetPreferredBrowser(preferred) => {
                self.prev_browser_settings = Some(self.browser_settings.clone());
                self.browser_settings.preferred_browser = preferred.clone();
                let perm = if self.browser_settings.permission.is_empty() {
                    "always".to_string()
                } else {
                    self.browser_settings.permission.clone()
                };
                Task::perform(
                    ipc::patch_browser_settings(preferred, perm),
                    Message::BrowserSettingsLoaded,
                )
            }
            Message::SetBrowserPermission(perm) => {
                self.prev_browser_settings = Some(self.browser_settings.clone());
                self.browser_settings.permission = perm.clone();
                let preferred = self.browser_settings.preferred_browser.clone();
                Task::perform(
                    ipc::patch_browser_settings(preferred, perm),
                    Message::BrowserSettingsLoaded,
                )
            }
            Message::StartSpeakToWindow => {
                let mut tasks: Vec<Task<Message>> = Vec::new();
                if !self.screen_capturing {
                    self.screen_capturing = true;
                    self.speak_to_window_pending = true;
                    tasks.push(Task::perform(
                        capture::capture_screen_mode(capture::ScreenshotMode::FullScreen),
                        Message::ScreenCaptured,
                    ));
                }
                if self.voice_recorder.is_none() && !self.voice_stopping {
                    match VoiceRecorder::start() {
                        Ok(rec) => {
                            self.voice_recorder = Some(rec);
                            self.recording_seconds = 0;
                            self.show_toast(t(self.locale, "Speak to Window"));
                        }
                        Err(e) => {
                            self.speak_to_window_pending = false;
                            self.error_banner = Some(e);
                        }
                    }
                }
                Task::batch(tasks)
            }
            Message::AskGeminiWithSelection => {
                let selected = self
                    .text_selection_ask
                    .take()
                    .or_else(selectable_text::current_selection_snapshot);
                selectable_text::clear_selection_snapshot();
                if let Some(sel) = selected {
                    let trimmed = sel.text.trim();
                    if !trimmed.is_empty() {
                        self.reply_quote = Some(trimmed.to_string());
                    }
                }
                Task::none()
            }
            Message::ClearReplyQuote => {
                self.reply_quote = None;
                Task::none()
            }
            Message::DismissSelectionAsk => {
                self.text_selection_ask = None;
                selectable_text::clear_selection_snapshot();
                Task::none()
            }
            Message::EditorAction(action) => {
                let is_edit = action.is_edit();
                self.composer.perform(action);
                if is_edit {
                    let current = self.composer.text();
                    self.composer_has_text = !current.trim().is_empty();
                    self.mention_query = extract_mention_query(&current);
                }
                Task::none()
            }
            Message::RemoveAttachment(idx) => {
                if idx < self.attached_files.len() {
                    let removed = self.attached_files.remove(idx);
                    self.attached_file_sizes.remove(&removed);
                    self.attached_image_thumbs.remove(&removed);
                    let local_url = format!("local://{}", removed.display());
                    let cache_key = markdown_view::turn_attachment_cache_key(&local_url);
                    if self.library_image_cache.remove(&cache_key).is_some()
                        && let Some(sz) = self.library_image_sizes.remove(&cache_key)
                    {
                        self.library_image_bytes = self.library_image_bytes.saturating_sub(sz);
                    }
                    self.library_image_order.retain(|k| k != &cache_key);
                    capture::remove_managed_media_file(&removed);
                }
                Task::none()
            }
            Message::SendPrompt => {
                if self.is_conv_busy(self.active_conv_id.as_deref()) {
                    return self.enqueue_current_composer();
                }
                let prompt = self.composer.text().trim().to_string();
                if prompt.is_empty() && self.attached_files.is_empty() {
                    return Task::none();
                }
                let Some(prompt) = self.prepare_computer_use_prompt(prompt) else {
                    return Task::none();
                };
                let reply_quote = self.reply_quote.take();
                self.composer = text_editor::Content::new();
                self.composer_has_text = false;
                let files = std::mem::take(&mut self.attached_files);
                self.attached_file_sizes.clear();
                let _ = std::mem::take(&mut self.attached_image_thumbs);
                self.active_section = ActiveSection::Chat;
                self.dispatch_prompt_with_quote(prompt, files, reply_quote)
            }
            Message::QueuePrompt => self.enqueue_current_composer(),
            Message::SendBtnPressed => {
                self.queued.send_hold_seq = self.queued.send_hold_seq.wrapping_add(1).max(1);
                let seq = self.queued.send_hold_seq;
                self.queued.send_hold_started = Some(Instant::now());
                self.queued.send_hold_queued = false;
                Task::perform(
                    async {
                        tokio::time::sleep(Duration::from_millis(
                            queued_messages::SEND_LONG_PRESS_MS,
                        ))
                        .await;
                    },
                    move |_| Message::SendHoldElapsed(seq),
                )
            }
            Message::SendHoldElapsed(seq) => {
                if seq == self.queued.send_hold_seq && self.queued.send_hold_started.is_some() {
                    self.queued.send_hold_started = None;
                    self.queued.send_hold_queued = true;
                    return self.enqueue_current_composer();
                }
                Task::none()
            }
            Message::SendBtnHovered(hovered) => {
                self.queued.send_btn_hovered = hovered;
                if !hovered {
                    self.queued.send_hold_started = None;
                    self.queued.send_hold_queued = false;
                }
                Task::none()
            }
            Message::SendBtnReleased => {
                self.queued.send_btn_hovered = false;
                let was_holding = self.queued.send_hold_started.take().is_some();
                let already_queued = std::mem::take(&mut self.queued.send_hold_queued);
                if was_holding && !already_queued {
                    return self.update(Message::SendPrompt);
                }
                Task::none()
            }
            Message::ToggleQueuedPanel => {
                let key = self.active_queue_key();
                self.queued.toggle_collapsed(&key);
                Task::none()
            }
            Message::RefreshUsageLimits => {
                self.show_toast(t(self.locale, "Refreshing usage limits..."));
                Task::batch([
                    Task::perform(ipc::get_usage(), Message::UsageLoaded),
                    Task::perform(ipc::get_quota(), Message::QuotaLoaded),
                ])
            }
            Message::ToggleChatNotify(cid) => {
                let enabled = self.chat_notify.toggle(&cid);
                self.conv_menu_target = None;
                self.show_toast(t(
                    self.locale,
                    if enabled {
                        "Notifications enabled for this chat"
                    } else {
                        "Notifications disabled for this chat"
                    },
                ));
                Task::none()
            }
            Message::ToggleDefaultChatNotify => {
                let next = !self.chat_notify.default_enabled;
                self.chat_notify.set_default_enabled(next);
                self.show_toast(t(
                    self.locale,
                    if next {
                        "Default chat notifications enabled"
                    } else {
                        "Default chat notifications disabled"
                    },
                ));
                Task::none()
            }
            Message::ToggleGoalsCollapsed => {
                if let Some(cid) = self.active_conv_id.clone() {
                    self.goals.toggle_collapsed(&cid);
                }
                Task::none()
            }
            Message::ToggleGoalsEditor => {
                self.goals.editor_open = !self.goals.editor_open;
                if self.goals.editor_open
                    && let Some(cid) = self.active_conv_id.as_deref()
                    && let Some(st) = self.goals.state_for(cid)
                {
                    self.goals.main_goal_draft = st.main_goal.clone();
                }
                Task::none()
            }
            Message::GoalMainDraftChanged(v) => {
                self.goals.main_goal_draft = v;
                Task::none()
            }
            Message::SaveMainGoal => {
                let Some(cid) = self.active_conv_id.clone() else {
                    return Task::none();
                };
                let gseq = self.goals.next_req_seq(&cid);
                let draft = self.goals.main_goal_draft.trim().to_string();
                let state = self.goals.ensure_mut(&cid);
                state.main_goal = draft;
                state.goal_verified = false;
                state.auto_turns_used = 0;
                let snapshot = state.clone();
                Task::perform(
                    ipc_inspector::put_conversation_goals(cid, snapshot),
                    move |r| Message::GoalsLoaded(gseq, r),
                )
            }
            Message::GoalNewTaskDraftChanged(v) => {
                self.goals.new_task_draft = v;
                Task::none()
            }
            Message::AddGoalTask => {
                let Some(cid) = self.active_conv_id.clone() else {
                    return Task::none();
                };
                let text_val = self.goals.new_task_draft.trim().to_string();
                if text_val.is_empty() {
                    return Task::none();
                }
                self.goals.new_task_draft.clear();
                let gseq = self.goals.next_req_seq(&cid);
                let local_id = self.goals.next_local_id(&cid);
                let state = self.goals.ensure_mut(&cid);
                state.items.push(ipc_inspector::GoalItem {
                    id: local_id,
                    text: text_val,
                    status: "pending".to_string(),
                    source: "user".to_string(),
                });
                state.goal_verified = false;
                let snapshot = state.clone();
                Task::perform(
                    ipc_inspector::put_conversation_goals(cid, snapshot),
                    move |r| Message::GoalsLoaded(gseq, r),
                )
            }
            Message::ToggleGoalItemStatus(item_id) => {
                if !self.goals.editor_open {
                    return Task::none();
                }
                let Some(cid) = self.active_conv_id.clone() else {
                    return Task::none();
                };
                let gseq = self.goals.next_req_seq(&cid);
                let state = self.goals.ensure_mut(&cid);
                if let Some(item) = state.items.iter_mut().find(|i| i.id == item_id) {
                    item.status = match item.status.as_str() {
                        "pending" => "in_progress".to_string(),
                        "in_progress" => "done".to_string(),
                        _ => "pending".to_string(),
                    };
                    if item.status != "done" {
                        state.goal_verified = false;
                    }
                }
                let snapshot = state.clone();
                Task::perform(
                    ipc_inspector::put_conversation_goals(cid, snapshot),
                    move |r| Message::GoalsLoaded(gseq, r),
                )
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
