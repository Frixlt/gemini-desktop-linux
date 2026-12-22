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
    pub(super) fn update_notebooks_pages(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::ConversationUnreadSynced(cid, res) => {
                match res {
                    Ok((updated_id, unread)) => {
                        if let Some(c) = self
                            .conversations
                            .iter_mut()
                            .find(|c| c.conversation_id == updated_id)
                        {
                            c.has_unread = unread;
                        }
                    }
                    Err(_) => {
                        if let Some(c) = self
                            .conversations
                            .iter_mut()
                            .find(|c| c.conversation_id == cid)
                        {
                            c.has_unread = true;
                        }
                    }
                }
                Task::none()
            }
            Message::ShareConversation(conv_id, title) => {
                self.conv_menu_target = None;
                self.header_conv_menu_open = false;
                Task::perform(
                    ipc::share_conversation(conv_id, title),
                    Message::ConversationShared,
                )
            }
            Message::ConversationShared(Ok(res)) => {
                let url = res.url;
                self.show_toast(format!(
                    "{}: {url}",
                    t(self.locale, "Share link copied")
                ));
                clipboard::write(url)
            }
            Message::ConversationShared(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to share chat")
                ));
                Task::none()
            }
            Message::BranchConversation(idx) => {
                if self.branching_msg_idx.is_some() || self.is_streaming {
                    return Task::none();
                }
                let Some(conv_id) = self.active_conv_id.clone() else {
                    return Task::none();
                };
                let (req_id, resp_id) = self
                    .messages
                    .get(idx)
                    .map(|m| (m.request_id.clone(), m.response_id.clone()))
                    .unwrap_or_default();
                self.branching_msg_idx = Some(idx);
                Task::perform(
                    ipc::branch_conversation(conv_id, req_id, resp_id),
                    Message::ConversationBranched,
                )
            }
            Message::ConversationBranched(Ok(conv)) => {
                self.branching_msg_idx = None;
                if conv.conversation_id.is_empty() {
                    return Task::none();
                }
                let conv_id = conv.conversation_id.clone();
                let title = if conv.title.is_empty() {
                    t(self.locale, "New chat").to_string()
                } else {
                    conv.title.clone()
                };
                self.conversations
                    .retain(|c| c.conversation_id != conv_id);
                self.conversations.insert(0, conv);
                self.show_toast(t(self.locale, "Branched into a new chat"));
                self.update_inner(Message::SelectConversation(conv_id, title))
            }
            Message::ConversationBranched(Err(e)) => {
                self.branching_msg_idx = None;
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to branch chat")
                ));
                Task::none()
            }
            Message::AddConvToNotebook(conv_id, nb_id) => {
                self.conv_menu_target = None;
                self.conv_menu_notebook_sub = false;
                Task::perform(
                    ipc::add_conversation_to_notebook(nb_id, conv_id),
                    Message::ConvAddedToNotebook,
                )
            }
            Message::ConvAddedToNotebook(Ok(())) => {
                self.show_toast(t(self.locale, "Added conversation to notebook"));
                Task::perform(ipc::list_notebooks(), Message::NotebooksLoaded)
            }
            Message::ConvAddedToNotebook(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to add to notebook")
                ));
                Task::none()
            }
            Message::DeleteConversation(conv_id) => {
                self.conv_menu_target = None;
                self.header_conv_menu_open = false;
                Task::perform(
                    ipc::delete_conversation(conv_id),
                    Message::ConversationDeleted,
                )
            }
            Message::ConversationDeleted(Ok(deleted_id)) => {
                self.conversations
                    .retain(|c| c.conversation_id != deleted_id);
                self.pending_approval_convs.remove(&deleted_id);
                self.probed_waiting_convs.retain(|(id, _)| id != &deleted_id);
                self.last_turn_ids.remove(&deleted_id);
                self.queued.clear_conv(&deleted_id);
                let task = if self.active_conv_id.as_deref() == Some(deleted_id.as_str()) {
                    self.update_inner(Message::NewChat)
                } else {
                    Task::none()
                };
                self.show_toast(t(self.locale, "Conversation deleted"));
                task
            }
            Message::ConversationDeleted(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to delete chat")
                ));
                Task::none()
            }
            Message::SendFeedback(idx, positive) => {
                let seq = self.conv_load_seq;
                let prev = self.message_feedback.insert(idx, positive);
                let conv_id = self.active_conv_id.clone().unwrap_or_default();
                let (req_id, resp_id) = self
                    .messages
                    .get(idx)
                    .map(|m| (m.request_id.clone(), m.response_id.clone()))
                    .unwrap_or_default();
                self.show_toast(t(
                    self.locale,
                    if positive {
                        "Sent positive feedback"
                    } else {
                        "Sent feedback for improvement"
                    },
                ));
                Task::perform(
                    ipc::send_feedback(conv_id, req_id, resp_id, positive),
                    move |res| Message::FeedbackSent(seq, idx, prev, res),
                )
            }
            Message::FeedbackSent(_, _, _, Ok(())) => Task::none(),
            Message::FeedbackSent(seq, idx, prev, Err(e)) => {
                if seq != self.conv_load_seq {
                    return Task::none();
                }
                match prev {
                    Some(v) => {
                        self.message_feedback.insert(idx, v);
                    }
                    None => {
                        self.message_feedback.remove(&idx);
                    }
                }
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to send feedback")
                ));
                Task::none()
            }

            // --- Notebooks ---
            Message::NewNotebook => {
                self.active_section = ActiveSection::Notebooks;
                self.notebook_editor_open = true;
                self.editing_notebook = Notebook {
                    title: t(self.locale, "New notebook").into(),
                    ..Notebook::default()
                };
                self.notebook_notes_editor = text_editor::Content::new();
                Task::none()
            }
            Message::OpenNotebook(id) => {
                self.active_section = ActiveSection::Notebooks;
                self.notebook_editor_open = true;
                if let Some(nb) = self.notebooks.iter().find(|n| n.id == id).cloned() {
                    self.notebook_notes_editor = text_editor::Content::with_text(&nb.notes);
                    self.editing_notebook = nb;
                }
                Task::none()
            }
            Message::CloseNotebookEditor => {
                self.notebook_editor_open = false;
                Task::none()
            }
            Message::NotebookTitleChanged(v) => {
                self.editing_notebook.title = v;
                Task::none()
            }
            Message::NotebookEmojiChanged(v) => {
                self.editing_notebook.emoji = v;
                Task::none()
            }
            Message::NotebookDescChanged(v) => {
                self.editing_notebook.description = v;
                Task::none()
            }
            Message::NotebookNotesAction(action) => {
                self.notebook_notes_editor.perform(action);
                Task::none()
            }
            Message::NotebookUrlDraftChanged(v) => {
                self.notebook_url_draft = v;
                Task::none()
            }
            Message::AddNotebookUrlSource => {
                let raw = self.notebook_url_draft.trim().to_string();
                if raw.starts_with("http://") || raw.starts_with("https://") {
                    if !self.editing_notebook.sources.contains(&raw) {
                        self.editing_notebook.sources.push(raw);
                    }
                    self.notebook_url_draft.clear();
                } else if !raw.is_empty() {
                    self.show_toast(t(self.locale, "Please enter a valid http:// or https:// URL"));
                }
                Task::none()
            }
            Message::NotebookTextDraftChanged(v) => {
                self.notebook_text_draft = v;
                Task::none()
            }
            Message::AddNotebookTextSource => {
                let raw = self.notebook_text_draft.trim().to_string();
                if !raw.is_empty() {
                    let existing = self.notebook_notes_editor.text();
                    let next = if existing.trim().is_empty() {
                        raw
                    } else {
                        format!("{existing}\n\n{raw}")
                    };
                    self.notebook_notes_editor = text_editor::Content::with_text(&next);
                    self.notebook_text_draft.clear();
                }
                Task::none()
            }
            Message::AddNotebookSource => {
                Task::perform(
                    filepicker::pick_files(self.locale),
                    Message::NotebookSourcesPicked,
                )
            }
            Message::NotebookSourcesPicked(Ok(paths)) => {
                for p in paths {
                    let s = p.to_string_lossy().to_string();
                    if !self.editing_notebook.sources.contains(&s) {
                        self.editing_notebook.sources.push(s);
                    }
                }
                Task::none()
            }
            Message::NotebookSourcesPicked(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to pick source files")
                ));
                Task::none()
            }
            Message::RemoveNotebookSource(idx) => {
                if idx < self.editing_notebook.sources.len() {
                    self.editing_notebook.sources.remove(idx);
                }
                Task::none()
            }
            Message::SaveNotebook => {
                let mut nb = self.editing_notebook.clone();
                nb.notes = self.notebook_notes_editor.text();
                Task::perform(ipc::upsert_notebook(nb), Message::NotebookSaved)
            }
            Message::NotebookSaved(Ok(saved)) => {
                self.editing_notebook = saved.clone();
                self.notebooks.retain(|n| n.id != saved.id);
                self.notebooks.insert(0, saved);
                self.show_toast(t(self.locale, "Notebook saved"));
                Task::none()
            }
            Message::NotebookSaved(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to save notebook")
                ));
                Task::none()
            }
            Message::DeleteNotebook(id) => {
                Task::perform(ipc::delete_notebook(id), Message::NotebookDeleted)
            }
            Message::NotebookDeleted(Ok(id)) => {
                self.notebooks.retain(|n| n.id != id);
                if self.editing_notebook.id == id {
                    self.editing_notebook = Notebook::default();
                    self.notebook_notes_editor = text_editor::Content::new();
                }
                self.show_toast(t(self.locale, "Notebook deleted"));
                Task::none()
            }
            Message::NotebookDeleted(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to delete notebook")
                ));
                Task::none()
            }
            Message::ChatWithNotebook => {
                let nb = self.editing_notebook.clone();
                let notes = self.notebook_notes_editor.text().trim().to_string();
                let mut files = Vec::new();
                for src in &nb.sources {
                    let p = PathBuf::from(src);
                    if p.is_file() {
                        files.push(p);
                    }
                }
                self.reset_chat_state(true);
                if nb.is_remote && !nb.id.is_empty() {
                    self.active_project_id = Some(nb.id.clone());
                }
                for old in std::mem::take(&mut self.attached_files) {
                    capture::remove_managed_media_file(&old);
                }
                self.attached_file_sizes.clear();
                self.attached_image_thumbs.clear();
                for f in files {
                    self.stage_attached_file(f);
                }
                let nb_title = t(self.locale, &nb.title);
                let prompt = if notes.is_empty() {
                    match self.locale {
                        Locale::Ko => crate::i18n::ko_fmt1("nb_prompt_no_notes", nb_title),
                        Locale::En => format!(
                            "[Notebook: {}] Analyze the attached source materials and summarize the key points.",
                            nb_title
                        ),
                        Locale::Ja => format!(
                            "[ノートブック: {}] 添付されたソース資料を分析し、要点をまとめてください。",
                            nb_title
                        ),
                        Locale::Zh => format!(
                            "[笔记本: {}] 请分析附带的来源资料并总结要点。",
                            nb_title
                        ),
                        Locale::Ru => format!(
                            "[Блокнот: {}] Проанализируй прикреплённые источники и кратко перечисли ключевые тезисы.",
                            nb_title
                        ),
                    }
                } else {
                    match self.locale {
                        Locale::Ko => crate::i18n::ko_fmt2("nb_prompt_with_notes", nb_title, &notes),
                        Locale::En => format!(
                            "[Notebook: {}]\nNotes context:\n{}\n\nSummarize the key points from these notes and attached sources and get ready for questions.",
                            nb_title, notes
                        ),
                        Locale::Ja => format!(
                            "[ノートブック: {}]\nメモコンテキスト:\n{}\n\n上記のメモと添付ソースをもとに要点を整理し、質問に答えられるよう準備してください。",
                            nb_title, notes
                        ),
                        Locale::Zh => format!(
                            "[笔记本: {}]\n笔记上下文:\n{}\n\n请根据以上笔记和附带来源整理要点，并准备好回答后续问题。",
                            nb_title, notes
                        ),
                        Locale::Ru => format!(
                            "[Блокнот: {}]\nКонтекст заметок:\n{}\n\nПодведи итог по этим заметкам и прикреплённым источникам и будь готов к вопросам.",
                            nb_title, notes
                        ),
                    }
                };
                self.composer = text_editor::Content::with_text(&prompt);
                self.composer_has_text = !prompt.trim().is_empty();
                self.show_toast(match self.locale {
                    Locale::Ko => crate::i18n::ko_fmt1("nb_attached_toast", nb_title),
                    Locale::En => format!("Connected sources from notebook '{}' to chat", nb_title),
                    Locale::Ja => format!("ノートブック「{}」のソースをチャットに接続しました", nb_title),
                    Locale::Zh => format!("已将笔记本“{}”的来源连接到对话", nb_title),
                    Locale::Ru => format!("Источники блокнота «{}» подключены к чату", nb_title),
                });
                Task::none()
            }

            // --- Scheduled actions ---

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
