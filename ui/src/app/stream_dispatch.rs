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
    pub(crate) fn dispatch_prompt(&mut self, prompt: String, files: Vec<PathBuf>) -> Task<Message> {
        self.dispatch_prompt_with_quote(prompt, files, None)
    }

    pub(crate) fn dispatch_prompt_with_quote(
        &mut self,
        prompt: String,
        files: Vec<PathBuf>,
        quoted_text: Option<String>,
    ) -> Task<Message> {
        if let Some(handle) = self.stream_abort_handle.take() {
            handle.abort();
        }
        self.cleanup_stream_temp_files();
        if let Some(cid) = self.active_conv_id.as_deref() {
            self.pending_approval_convs.remove(cid);
        }
        let stream_seq = self.alloc_stream_seq();
        self.stream_seq = stream_seq;
        self.error_banner = None;
        self.model_menu_open = false;
        self.thinking_submenu_open = false;
        self.tools_menu_open = false;
        self.device_menu_open = false;
        self.mention_query = None;
        self.chat_scrolled_up = false;
        self.refreshing_conversation = false;
        self.manual_refresh_in_flight = false;
        self.manual_refresh_pending = false;
        self.pending_final_sync = None;
        self.preserve_scroll_on_turns_load = false;
        self.is_streaming = true;
        self.stream_started_at = Some(Instant::now());
        self.last_stream_ended_at = None;
        self.streaming_req_id.clear();
        self.last_stream_reparse = None;
        self.last_stream_scroll = None;
        self.stream_markdown_dirty = false;
        self.stream_had_attachments = !files.is_empty();
        self.stream_temp_files = files
            .iter()
            .filter(|p| capture::is_managed_media_file(p))
            .cloned()
            .collect();

        let file_names: Vec<String> = files
            .iter()
            .map(|p| {
                p.file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| p.display().to_string())
            })
            .collect();
        let file_paths: Vec<String> = files
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();

        let display_text = if prompt.is_empty() && !file_names.is_empty() {
            let is_audio = file_names.iter().any(|n| n.ends_with(".wav"));
            t(
                self.locale,
                if is_audio {
                    "Please listen to the attached audio recording and respond."
                } else {
                    "Please review and explain the attached screen/files."
                },
            )
            .to_string()
        } else {
            prompt
        };

        let fast_computer_use = file_paths.is_empty() && self.runs_fast(&display_text);
        let is_task = self.composer_mode == ComposerMode::Task;
        let use_remote_device =
            is_task || self.active_conv_is_monothread || self.active_conv_is_agent;
        let target_dev = if use_remote_device {
            self.selected_target_device()
        } else {
            None
        };
        let target_device_id = target_dev.map(|d| d.device_id.clone()).unwrap_or_default();
        let target_device_name = target_dev.map(|d| d.device_name.clone()).unwrap_or_default();

        let quoted_text = quoted_text
            .map(|q| q.trim().to_string())
            .filter(|q| !q.is_empty())
            .unwrap_or_default();
        let mut user_msg = ChatMessage::user(display_text.clone(), file_names);
        user_msg.quoted_text = quoted_text.clone();
        let mut screenshot_idx = 0usize;
        let mut opt_items = Vec::with_capacity(files.len());
        for p in &files {
            let is_img = capture::is_image_file(p);
            let label = if is_img && capture::is_screenshot_file(p) {
                screenshot_idx += 1;
                format!("{} {}", t(self.locale, "Screenshot"), screenshot_idx)
            } else {
                p.file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| {
                        t(self.locale, if is_img { "Images" } else { "File" }).to_string()
                    })
            };
            let url = format!("local://{}", p.display());
            if is_img {
                let cache_key = markdown_view::turn_attachment_cache_key(&url);
                if !self.library_image_cache.contains_key(&cache_key) {
                    if let Some(handle) = self.attached_image_thumbs.get(p).cloned() {
                        let bytes_len = std::fs::metadata(p).map(|m| m.len() as usize).unwrap_or(0);
                        self.cache_library_image(cache_key, bytes_len, handle);
                    } else if let Ok(bytes) = std::fs::read(p) {
                        let bytes_len = bytes.len();
                        let handle = image::Handle::from_bytes(bytes);
                        self.cache_library_image(cache_key, bytes_len, handle);
                    }
                }
            }
            opt_items.push(TurnAttachment {
                name: label,
                mime_type: guess_attachment_mime(p).to_string(),
                url,
                width: 0,
                height: 0,
            });
        }
        if !opt_items.is_empty() {
            user_msg.attachment_items = opt_items;
        }
        user_msg.attachment_paths = files;
        self.messages.push(user_msg);
        let mut model_msg = ChatMessage::model(String::new(), String::new(), String::new());
        if is_task && !target_device_name.is_empty() {
            model_msg.target_device_name = target_device_name.clone();
            model_msg.status_text = match self.locale {
                Locale::Ko => crate::i18n::ko_fmt1("dispatching_remote", &target_device_name),
                Locale::En => format!("Sending remote task to {target_device_name}..."),
                Locale::Ja => format!("{target_device_name} にリモートタスクを送信中..."),
                Locale::Zh => format!("正在向 {target_device_name} 发送远程任务..."),
                Locale::Ru => format!("Отправка удалённой задачи на {target_device_name}..."),
            };
        }
        self.messages.push(model_msg);

        let (mode_category, mode_variant_id, supports_thinking) = match self.selected_model() {
            Some(m) => (m.mode_category, m.id.clone(), m.supports_thinking),
            None => (0, String::new(), false),
        };
        let feature_mode = std::mem::take(&mut self.selected_feature_mode);
        let thinking_level = if supports_thinking {
            self.thinking_level
        } else {
            0
        };

        let api_text = if !display_text.starts_with("[Goal-Loop Auto-Continue]")
            && !display_text.starts_with("[Active Goals & Task Plan]")
            && let Some(cid) = self.active_conv_id.as_deref()
            && let Some(st) = self.goals.state_for(cid)
            && let Some(prefix) = goals_panel::format_goal_context_prefix(st)
        {
            format!("{prefix}{display_text}")
        } else {
            display_text
        };

        let req = ChatStreamRequest {
            text: api_text,
            quoted_text,
            conversation_id: if self.temporary_chat {
                String::new()
            } else {
                self.active_conv_id.clone().unwrap_or_default()
            },
            parent_request_id: if self.temporary_chat {
                String::new()
            } else {
                self.parent_request_id.clone()
            },
            parent_response_id: if self.temporary_chat {
                String::new()
            } else {
                self.parent_response_id.clone()
            },
            temporary: self.temporary_chat,
            bot_id: self.active_bot_id.clone().unwrap_or_default(),
            project_id: self.active_project_id.clone().unwrap_or_default(),
            mode_category,
            mode_variant_id,
            skip_thinking: false,
            thinking_level,
            feature_mode,
            personal_intelligence: self.personal_intelligence,
            agent_task: use_remote_device,
            agent_direct_message: self.active_conv_is_monothread,
            target_device_id,
            target_device_name,
            file_paths,
            fast_computer_use,
        };

        let (stream_task, handle) = Task::run(ipc::stream_chat(req), move |ev| {
            Message::StreamReceived(stream_seq, ev)
        })
        .abortable();
        self.stream_abort_handle = Some(handle);

        Task::batch([stream_task, Self::scroll_to_bottom()])
    }

    pub(crate) fn stage_attached_file(&mut self, path: PathBuf) -> bool {
        const MAX_ATTACHMENTS: usize = 10;
        const MAX_ATTACHMENT_BYTES: u64 = 20 * 1024 * 1024;

        let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        let already_attached = self.attached_files.iter().any(|existing| {
            existing == &path
                || std::fs::canonicalize(existing)
                    .map(|c| c == canonical)
                    .unwrap_or(false)
        });
        if already_attached {
            return false;
        }
        if self.attached_files.len() >= MAX_ATTACHMENTS {
            self.show_toast(match self.locale {
                Locale::Ko => crate::i18n::ko_fmt1("max_attachments", &MAX_ATTACHMENTS.to_string()),
                Locale::En => format!("You can attach up to {MAX_ATTACHMENTS} files"),
                Locale::Ja => format!("ファイルは最大 {MAX_ATTACHMENTS} 件まで添付できます"),
                Locale::Zh => format!("最多只能附加 {MAX_ATTACHMENTS} 个文件"),
                Locale::Ru => format!("Можно прикрепить не более {MAX_ATTACHMENTS} файлов"),
            });
            return false;
        }
        let file_size = match std::fs::metadata(&path) {
            Ok(meta) => {
                if meta.is_dir() {
                    self.show_toast(t(self.locale, "Directories cannot be attached"));
                    return false;
                }
                if meta.len() == 0 {
                    self.show_toast(match self.locale {
                        Locale::Ko => crate::i18n::t(Locale::Ko, "Cannot attach an empty file").to_string(),
                        Locale::En => "Cannot attach an empty file".to_string(),
                        Locale::Ja => "空のファイルは添付できません".to_string(),
                        Locale::Zh => "无法附加空文件".to_string(),
                        Locale::Ru => "Нельзя прикрепить пустой файл".to_string(),
                    });
                    return false;
                }
                if meta.len() > MAX_ATTACHMENT_BYTES {
                    self.show_toast(match self.locale {
                        Locale::Ko => crate::i18n::t(Locale::Ko, "Files up to 20MB are supported").to_string(),
                        Locale::En => "File exceeds the 20 MB limit".to_string(),
                        Locale::Ja => "ファイルサイズは最大 20MB までです".to_string(),
                        Locale::Zh => "文件大小不能超过 20 MB".to_string(),
                        Locale::Ru => "Файл превышает лимит 20 МБ".to_string(),
                    });
                    return false;
                }
                meta.len()
            }
            Err(_) => {
                self.show_toast(match self.locale {
                    Locale::Ko => crate::i18n::t(Locale::Ko, "Failed to read attachment file").to_string(),
                    Locale::En => "Cannot read the selected file".to_string(),
                    Locale::Ja => "選択したファイルを読み込めません".to_string(),
                    Locale::Zh => "无法读取所选文件".to_string(),
                    Locale::Ru => "Не удалось прочитать выбранный файл".to_string(),
                });
                return false;
            }
        };
        if capture::is_image_file(&path) {
            let (handle, bytes_len) = if let Ok(bytes) = std::fs::read(&path) {
                let len = bytes.len();
                (image::Handle::from_bytes(bytes), len)
            } else {
                (image::Handle::from_path(&path), 0)
            };
            let local_url = format!("local://{}", path.display());
            let cache_key = markdown_view::turn_attachment_cache_key(&local_url);
            self.cache_library_image(cache_key, bytes_len, handle.clone());
            self.attached_image_thumbs.insert(path.clone(), handle);
        }
        self.attached_file_sizes.insert(path.clone(), file_size);
        self.attached_files.push(path);
        true
    }

    pub(crate) fn cleanup_stream_temp_files(&mut self) {
        for path in std::mem::take(&mut self.stream_temp_files) {
            capture::remove_managed_media_file(&path);
        }
    }

    pub(crate) fn cancel_active_stream(&mut self) {
        self.stream_seq = self.alloc_stream_seq();
        if let Some(handle) = self.stream_abort_handle.take() {
            handle.abort();
        }
        self.is_streaming = false;
        self.streaming_req_id.clear();
        self.cleanup_stream_temp_files();
    }

    pub(crate) fn alloc_stream_seq(&mut self) -> u64 {
        self.next_stream_seq = self.next_stream_seq.max(self.stream_seq).wrapping_add(1).max(1);
        self.next_stream_seq
    }

    pub(crate) fn confirmation_dedup_key(
        conv_id: &str,
        req_id: &str,
        resp_id: &str,
        conf: &ToolConfirmation,
        _raw_text_len: usize,
    ) -> String {
        if !resp_id.is_empty() {
            resp_id.to_string()
        } else {
            format!(
                "{conv_id}|{req_id}|{}|{}|{}",
                conf.title, conf.command, conf.description
            )
        }
    }

}
