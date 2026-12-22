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
    pub(super) fn update_tool_cards_files(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::ToggleToolCard(key) => {
                if !self.expanded_tool_cards.remove(&key) {
                    self.expanded_tool_cards.insert(key.clone());
                    let mut tasks = Vec::new();
                    if let Some((msg_s, tool_s)) = key.split_once(':')
                        && let (Ok(msg_idx), Ok(tool_idx)) =
                            (msg_s.parse::<usize>(), tool_s.parse::<usize>())
                        && let Some(act) = self
                            .messages
                            .get(msg_idx)
                            .and_then(|m| m.tool_activities.get(tool_idx))
                    {
                        let paths: Vec<PathBuf> = act
                            .viewed_images
                            .iter()
                            .map(PathBuf::from)
                            .collect();
                        for path in paths {
                            let cache_key = markdown_view::local_image_cache_key(&path);
                            tasks.push(self.load_local_image_on_demand(path, cache_key));
                        }
                    }
                    if !tasks.is_empty() {
                        return Task::batch(tasks);
                    }
                }
                Task::none()
            }
            Message::ToggleConfirmationExpand(msg_idx) => {
                if !self.expanded_confirmation_msgs.remove(&msg_idx) {
                    self.expanded_confirmation_msgs.insert(msg_idx);
                }
                Task::none()
            }
            Message::OpenCanvasPreview(msg_idx, art_idx) => {
                if let Some(art) = self
                    .messages
                    .get(msg_idx)
                    .and_then(|m| m.artifacts.get(art_idx))
                {
                    let parsed_markdown = if markdown_view::is_markdown_artifact(art) {
                        Some(markdown_view::ParsedMarkdown::parse(&art.content))
                    } else {
                        None
                    };
                    self.canvas_preview = Some(CanvasPreviewState {
                        msg_idx,
                        art_idx,
                        artifact: art.clone(),
                        parsed_markdown,
                        show_raw: false,
                    });
                }
                Task::none()
            }
            Message::ToggleCanvasRaw => {
                if let Some(preview) = &mut self.canvas_preview {
                    preview.show_raw = !preview.show_raw;
                }
                Task::none()
            }
            Message::CloseCanvasPreview => {
                self.canvas_preview = None;
                Task::none()
            }
            Message::ShowCanvasInChat => {
                let target_idx = self.canvas_preview.as_ref().map(|p| p.msg_idx);
                self.canvas_preview = None;
                self.active_section = ActiveSection::Chat;
                if let Some(pos) = target_idx
                    && !self.messages.is_empty()
                {
                    let denom = self.messages.len().saturating_sub(1).max(1) as f32;
                    let ratio = (pos as f32 / denom).clamp(0.0, 1.0);
                    return operation::snap_to(
                        CHAT_SCROLL_ID,
                        operation::RelativeOffset { x: 0.0, y: ratio },
                    );
                }
                Task::none()
            }
            Message::OpenDebugInfo(idx) => {
                if idx < self.messages.len() {
                    self.debug_info_msg_idx = Some(idx);
                    self.canvas_preview = None;
                    self.settings_modal_open = false;
                    self.search_modal_open = false;
                }
                Task::none()
            }
            Message::CloseDebugInfo => {
                self.debug_info_msg_idx = None;
                Task::none()
            }
            Message::CopyDebugInfo(idx) => {
                if let Some(msg) = self.messages.get(idx) {
                    let conv_id = self.active_conv_id.as_deref().unwrap_or("-");
                    let dump = format!(
                        "conversation_id: {}\nrequest_id: {}\nresponse_id: {}\nmodel_display_name: {}\nmodel_attribution: {}\nmemory_saved: {}\ntool_activities: {}\nartifacts: {}\nsegment_breaks: {}\ncollapsed_browsers: {}",
                        conv_id,
                        msg.request_id,
                        msg.response_id,
                        msg.model_display_name,
                        msg.model_name,
                        msg.memory_saved,
                        msg.tool_activities.len(),
                        msg.artifacts.len(),
                        msg.segment_breaks.len(),
                        msg.collapsed_browsers.len(),
                    );
                    self.show_toast(t(self.locale, "Copied to clipboard"));
                    clipboard::write(dump)
                } else {
                    Task::none()
                }
            }
            Message::AnimateGeneratedImage(msg_idx, img_idx) => {
                if self.is_streaming {
                    return Task::none();
                }
                let title_hint = self
                    .messages
                    .get(msg_idx)
                    .and_then(|m| m.generated_images.get(img_idx))
                    .map(|g| g.title.trim())
                    .filter(|s| !s.is_empty())
                    .map(|s| format!(" ({s})"))
                    .unwrap_or_default();
                let prompt = format!("animate this image into a GIF{title_hint}");
                self.dispatch_prompt(prompt, Vec::new())
            }
            Message::RefreshImports => {
                if self.imports_loading {
                    return Task::none();
                }
                self.imports_loading = true;
                Task::perform(ipc::list_imports(true), Message::ImportsLoaded)
            }
            Message::ImportsLoaded(Ok(entries)) => {
                self.imports_loading = false;
                self.imports_loaded = true;
                self.import_entries = entries;
                Task::none()
            }
            Message::ImportsLoaded(Err(_)) => {
                self.imports_loading = false;
                Task::none()
            }
            Message::DeleteImport(id) => {
                if id.is_empty() || self.deleting_import_id.is_some() {
                    return Task::none();
                }
                self.deleting_import_id = Some(id.clone());
                let id_cb = id.clone();
                Task::perform(ipc::delete_import(id), move |res| {
                    Message::ImportDeleted(id_cb, res)
                })
            }
            Message::ImportDeleted(id, Ok(())) => {
                self.deleting_import_id = None;
                self.import_entries.retain(|e| e.id != id);
                self.show_toast(t(self.locale, "Import deleted"));
                Task::none()
            }
            Message::ImportDeleted(_, Err(e)) => {
                self.deleting_import_id = None;
                self.error_banner = Some(e);
                Task::none()
            }
            Message::CopyImportPrompt => {
                self.show_toast(t(self.locale, "Copied to clipboard"));
                clipboard::write(IMPORT_EXTERNAL_AI_EXPORT_PROMPT.to_string())
            }
            Message::ImportMemoryDraftChanged(v) => {
                self.import_memory_draft = v;
                Task::none()
            }
            Message::SubmitImportMemory => {
                let raw = self.import_memory_draft.trim().to_string();
                if raw.is_empty() || self.is_streaming {
                    return Task::none();
                }
                self.import_memory_draft.clear();
                self.settings_modal_open = false;
                self.reset_for_page_prompt(true);
                let prompt = format!("Remember the following about me:\n\n{raw}");
                self.dispatch_prompt(prompt, Vec::new())
            }
            Message::RunCanvasHtml(msg_idx, art_idx) => {
                if let Some(art) = self
                    .messages
                    .get(msg_idx)
                    .and_then(|m| m.artifacts.get(art_idx))
                {
                    let title = art.title.clone();
                    let content = art.content.clone();
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                write_and_open_canvas_html(&title, &content)
                            })
                            .await
                            .map_err(|e| format!("Background task error: {e}"))?
                        },
                        Message::CanvasHtmlOpened,
                    );
                }
                Task::none()
            }
            Message::CanvasHtmlOpened(Ok(_)) => {
                self.show_toast(t(self.locale, "Opened Canvas HTML in browser"));
                Task::none()
            }
            Message::CanvasHtmlOpened(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to launch Canvas HTML")
                ));
                Task::none()
            }
            Message::OpenFilePicker => {
                self.model_menu_open = false;
                self.tools_menu_open = false;
                self.screenshot_menu_open = false;
                Task::perform(filepicker::pick_files(self.locale), Message::FilesPicked)
            }
            Message::FilesPicked(Ok(paths)) => {
                let mut added = 0usize;
                for p in paths {
                    if self.stage_attached_file(p) {
                        added += 1;
                    }
                }
                if added == 1 {
                    if let Some(last) = self.attached_files.last() {
                        let name = last
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| last.display().to_string());
                        self.show_toast(format!(
                            "{}: {name}",
                            t(self.locale, "Attached file")
                        ));
                    }
                } else if added > 1 {
                    self.show_toast(match self.locale {
                        Locale::Ko => crate::i18n::ko_fmt1("files_attached", &added.to_string()),
                        Locale::En => format!("Attached {added} files"),
                        Locale::Ja => format!("ファイルを {added}件 添付しました"),
                        Locale::Zh => format!("已附加 {added} 个文件"),
                        Locale::Ru => format!("Прикреплено файлов: {added}"),
                    });
                }
                Task::none()
            }
            Message::FilesPicked(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "File picker error")
                ));
                Task::none()
            }
            Message::ToggleScreenshotMenu => {
                self.screenshot_menu_open = !self.screenshot_menu_open;
                if self.screenshot_menu_open {
                    self.tools_menu_open = false;
                    self.model_menu_open = false;
                    self.thinking_submenu_open = false;
                    self.device_menu_open = false;
                }
                Task::none()
            }
            Message::CloseScreenshotMenu => {
                self.screenshot_menu_open = false;
                Task::none()
            }
            Message::StartScreenCaptureMode(mode) => {
                if self.screen_capturing {
                    return Task::none();
                }
                self.screen_capturing = true;
                self.model_menu_open = false;
                self.tools_menu_open = false;
                self.screenshot_menu_open = false;
                Task::perform(capture::capture_screen_mode(mode), Message::ScreenCaptured)
            }
            Message::PasteScreenshotFromClipboard => {
                self.screenshot_menu_open = false;
                self.tools_menu_open = false;
                Task::perform(capture::read_clipboard_media(), |result| {
                    Message::ClipboardMediaRead {
                        result,
                        fallback_to_editor: false,
                    }
                })
            }
            Message::ScreenCaptured(Ok(path)) => {
                self.screen_capturing = false;
                self.speak_to_window_pending = false;
                self.stage_attached_file(path);
                self.show_toast(t(self.locale, "Screenshot attached"));
                Task::none()
            }
            Message::ScreenCaptured(Err(e)) => {
                self.screen_capturing = false;
                if std::mem::take(&mut self.speak_to_window_pending) {
                    let _ = self.voice_recorder.take();
                    self.voice_stopping = false;
                    self.recording_seconds = 0;
                }
                if !e.contains("Cancel") && !e.to_ascii_lowercase().contains("cancel") {
                    self.error_banner = Some(e);
                }
                Task::none()
            }
            Message::OpenImagePreview {
                cache_key,
                title,
                source_url,
            } => {
                let load_task = if !self.library_image_cache.contains_key(&cache_key) {
                    if let Some(local_path) = resolve_local_file_link(&source_url) {
                        self.load_local_image_on_demand(local_path, cache_key.clone())
                    } else {
                        Task::none()
                    }
                } else {
                    Task::none()
                };
                self.image_preview = Some(ImagePreviewState {
                    cache_key,
                    title,
                    source_url,
                    zoom: 1.0,
                });
                load_task
            }
            Message::CloseImagePreview => {
                self.image_preview = None;
                Task::none()
            }
            Message::ImagePreviewZoomIn => {
                if let Some(p) = &mut self.image_preview {
                    p.zoom = (p.zoom + 0.25).clamp(0.5, 4.0);
                }
                Task::none()
            }
            Message::ImagePreviewZoomOut => {
                if let Some(p) = &mut self.image_preview {
                    p.zoom = (p.zoom - 0.25).clamp(0.5, 4.0);
                }
                Task::none()
            }
            Message::ImagePreviewZoomReset => {
                if let Some(p) = &mut self.image_preview {
                    p.zoom = 1.0;
                }
                Task::none()
            }
            Message::CopyPreviewImage => {
                let Some(preview) = self.image_preview.clone() else {
                    return Task::none();
                };
                Task::perform(
                    async move {
                        let bytes = if let Some(p) = resolve_local_file_link(&preview.source_url) {
                            tokio::task::spawn_blocking(move || std::fs::read(&p))
                                .await
                                .map_err(|e| format!("Failed to read local image: {e}"))?
                                .map_err(|e| format!("Failed to read local image: {e}"))?
                        } else if preview.source_url.starts_with("http://")
                            || preview.source_url.starts_with("https://")
                        {
                            ipc::fetch_library_image(preview.source_url).await?
                        } else {
                            return Err("No copyable image path available".into());
                        };
                        capture::copy_image_bytes_to_clipboard(bytes).await
                    },
                    Message::PreviewImageCopied,
                )
            }
            Message::PreviewImageCopied(Ok(())) => {
                self.show_toast(t(self.locale, "Image copied to clipboard"));
                Task::none()
            }
            Message::PreviewImageCopied(Err(e)) => {
                self.error_banner = Some(e);
                Task::none()
            }
            Message::OpenModelFile { name, url } => {
                let loc = self.locale;
                Task::perform(
                    async move {
                        let bytes = ipc::fetch_remote_file_bytes(url).await?;
                        let fname = name.clone();
                        tokio::task::spawn_blocking(move || {
                            capture::open_bytes_in_temp_viewer(&fname, &bytes)
                        })
                        .await
                        .map_err(|e| format!("Failed to open file: {e}"))??;
                        Ok(format!("{}: {name}", t(loc, "Opened in viewer")))
                    },
                    Message::ModelFileActionDone,
                )
            }
            Message::SaveModelFileToDownloads { name, url } => {
                let loc = self.locale;
                Task::perform(
                    async move {
                        let bytes = ipc::fetch_remote_file_bytes(url).await?;
                        let fname = name.clone();
                        let saved = tokio::task::spawn_blocking(move || {
                            capture::save_bytes_to_downloads(&fname, &bytes)
                        })
                        .await
                        .map_err(|e| format!("Failed to save file: {e}"))??;
                        Ok(format!(
                            "{}: {}",
                            t(loc, "Saved to Downloads"),
                            saved.display()
                        ))
                    },
                    Message::ModelFileActionDone,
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
