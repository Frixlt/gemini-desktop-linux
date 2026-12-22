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
    pub(super) fn update_schedules_tools(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::SetSchedFilter(f) => {
                self.sched_filter = f;
                Task::none()
            }
            Message::ToggleSchedOptions => {
                self.sched_options_open = !self.sched_options_open;
                Task::none()
            }
            Message::SchedTitleChanged(v) => {
                self.sched_title_draft = v;
                Task::none()
            }
            Message::SchedPromptChanged(v) => {
                self.sched_prompt_draft = v;
                Task::none()
            }
            Message::SchedTypeChanged(v) => {
                self.sched_type_draft = v;
                Task::none()
            }
            Message::SchedTimeChanged(v) => {
                self.sched_time_draft = v;
                Task::none()
            }
            Message::QuickCreateSchedule => {
                if !self.sched_prompt_draft.trim().is_empty() {
                    return self.update(Message::CreateSchedule);
                }
                self.sched_title_draft = t(self.locale, "Daily morning briefing").into();
                self.sched_prompt_draft = t(
                    self.locale,
                    "Summarize today's top 5 tech news stories and notable AI updates.",
                )
                .into();
                self.sched_type_draft = "daily".into();
                self.sched_time_draft = "09:00".into();
                self.show_toast(t(self.locale, "Filled schedule template"));
                Task::none()
            }
            Message::AddRecommendedSchedule(id, title, description, prompt) => Task::perform(
                ipc::add_recommended_schedule(id, title, description, prompt),
                Message::RecommendedScheduleAdded,
            ),
            Message::RecommendedScheduleAdded(Ok(title)) => {
                self.show_toast(format!(
                    "{}: {title}",
                    t(self.locale, "Added recommended schedule")
                ));
                Task::perform(ipc::list_schedules(), Message::SchedulesLoaded)
            }
            Message::RecommendedScheduleAdded(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to add recommended schedule")
                ));
                Task::none()
            }
            Message::CreateSchedule => {
                if self.sched_prompt_draft.trim().is_empty() {
                    self.show_toast(t(self.locale, "Please enter a prompt for the schedule"));
                    return Task::none();
                }
                let task = ScheduledTask {
                    title: if self.sched_title_draft.trim().is_empty() {
                        t(self.locale, "Scheduled briefing").into()
                    } else {
                        self.sched_title_draft.trim().to_string()
                    },
                    prompt: self.sched_prompt_draft.trim().to_string(),
                    schedule_type: self.sched_type_draft.clone(),
                    time_of_day: if self.sched_time_draft.trim().is_empty() {
                        "09:00".into()
                    } else {
                        self.sched_time_draft.trim().to_string()
                    },
                    enabled: true,
                    ..ScheduledTask::default()
                };
                Task::perform(ipc::create_schedule(task), Message::ScheduleCreated)
            }
            Message::ScheduleCreated(Ok(created)) => {
                self.sched_title_draft.clear();
                self.sched_prompt_draft.clear();
                self.schedules.insert(0, created);
                self.show_toast(t(self.locale, "Scheduled action created"));
                Task::none()
            }
            Message::ScheduleCreated(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to create schedule")
                ));
                Task::none()
            }
            Message::ToggleScheduleEnabled(id, enabled) => {
                Task::perform(ipc::patch_schedule(id, enabled), Message::SchedulePatched)
            }
            Message::SchedulePatched(Ok(updated)) => {
                for s in &mut self.schedules {
                    if s.id == updated.id {
                        *s = updated.clone();
                    }
                }
                Task::none()
            }
            Message::SchedulePatched(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to update schedule")
                ));
                Task::none()
            }
            Message::DeleteSchedule(id) => {
                Task::perform(ipc::delete_schedule(id), Message::ScheduleDeleted)
            }
            Message::ScheduleDeleted(Ok(id)) => {
                self.schedules.retain(|s| s.id != id);
                self.show_toast(t(self.locale, "Scheduled action deleted"));
                Task::none()
            }
            Message::ScheduleDeleted(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to delete schedule")
                ));
                Task::none()
            }
            Message::RunScheduleNow(id) => {
                self.running_schedule_id = Some(id.clone());
                let id_cb = id.clone();
                Task::perform(ipc::run_schedule_now(id), move |res| {
                    Message::ScheduleRunFinished(id_cb, res)
                })
            }
            Message::ScheduleRunFinished(_id, Ok(res)) => {
                self.running_schedule_id = None;
                let title_str = if res.title.is_empty() {
                    t(self.locale, "Chat saved")
                } else {
                    res.title.as_str()
                };
                self.show_toast(format!(
                    "{}: {title_str}",
                    t(self.locale, "Schedule run complete")
                ));
                Task::batch([
                    Task::perform(ipc::list_schedules(), Message::SchedulesLoaded),
                    self.reload_conversations(),
                ])
            }
            Message::ScheduleRunFinished(_id, Err(e)) => {
                self.running_schedule_id = None;
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to run schedule")
                ));
                Task::none()
            }

            // --- Library, images, and Student/Gem ---
            Message::SetLibraryFilter(f) => {
                self.library_filter = f;
                Task::none()
            }
            Message::AttachLibraryPath(path_str) => {
                let p = PathBuf::from(&path_str);
                if p.is_file() {
                    if self.stage_attached_file(p) {
                        self.active_section = ActiveSection::Chat;
                        self.show_toast(t(self.locale, "Attached library file to prompt"));
                    }
                } else {
                    self.show_toast(t(self.locale, "Original local file not found"));
                }
                Task::none()
            }
            Message::ImagePromptChanged(v) => {
                self.image_prompt_draft = v;
                Task::none()
            }
            Message::SetImageAspect(v) => {
                self.image_aspect = v;
                self.image_aspect_open = false;
                Task::none()
            }
            Message::SetImageStyle(v) => {
                self.image_style = v;
                self.image_style_open = false;
                Task::none()
            }
            Message::ToggleImageAspectMenu => {
                self.image_aspect_open = !self.image_aspect_open;
                if self.image_aspect_open {
                    self.image_style_open = false;
                }
                Task::none()
            }
            Message::ToggleImageStyleMenu => {
                self.image_style_open = !self.image_style_open;
                if self.image_style_open {
                    self.image_aspect_open = false;
                }
                Task::none()
            }
            Message::GenerateImagePrompt => {
                let raw = self.image_prompt_draft.trim().to_string();
                if raw.is_empty() {
                    self.show_toast(t(self.locale, "Please describe the image to generate"));
                    return Task::none();
                }
                self.image_prompt_draft.clear();
                self.image_aspect_open = false;
                self.image_style_open = false;
                self.reset_for_page_prompt(true);
                self.selected_feature_mode = FEATURE_MODE_IMAGE;
                let style_label = t(self.locale, &self.image_style);
                let full_prompt = match self.locale {
                    Locale::Ko => crate::i18n::ko_fmt3("img_gen_prompt", style_label, &self.image_aspect, &raw),
                    Locale::En => format!(
                        "Generate a high-quality image based on the following description.\n- Style: {}\n- Aspect ratio: {}\n- Description: {}",
                        style_label, self.image_aspect, raw
                    ),
                    Locale::Ja => format!(
                        "以下の説明をもとに高画質な画像を生成してください。\n- スタイル: {}\n- アスペクト比: {}\n- 説明: {}",
                        style_label, self.image_aspect, raw
                    ),
                    Locale::Zh => format!(
                        "请根据以下描述生成高质量图片。\n- 风格: {}\n- 宽高比: {}\n- 描述: {}",
                        style_label, self.image_aspect, raw
                    ),
                    Locale::Ru => format!(
                        "Создай качественное изображение по описанию.\n- Стиль: {}\n- Соотношение сторон: {}\n- Описание: {}",
                        style_label, self.image_aspect, raw
                    ),
                };
                self.dispatch_prompt(full_prompt, Vec::new())
            }
            Message::VideoPromptChanged(v) => {
                self.video_prompt_draft = v;
                Task::none()
            }
            Message::SetVideoAspect(v) => {
                self.video_aspect = v;
                Task::none()
            }
            Message::SetVideoDuration(v) => {
                self.video_duration = v;
                Task::none()
            }
            Message::SetVideoFormat(v) => {
                self.video_format = v;
                Task::none()
            }
            Message::SetVideoCategory(cat) => {
                self.video_category = cat;
                Task::none()
            }
            Message::SelectVideoTemplate(name, prompt) => {
                self.video_selected_template = Some(name);
                if self.video_prompt_draft.trim().is_empty() {
                    self.video_prompt_draft = prompt;
                }
                Task::none()
            }
            Message::ClearVideoTemplate => {
                self.video_selected_template = None;
                Task::none()
            }
            Message::GenerateVideoPrompt => {
                let raw = self.video_prompt_draft.trim().to_string();
                if raw.is_empty() {
                    self.show_toast(t(self.locale, "Please describe the video scene to generate"));
                    return Task::none();
                }
                self.video_prompt_draft.clear();
                self.reset_for_page_prompt(true);
                self.selected_feature_mode = FEATURE_MODE_VIDEO;
                let dur_label = t(self.locale, &self.video_duration);
                let is_gif = self.video_format == "gif";
                let full_prompt = match self.locale {
                    Locale::Ko => {
                        if is_gif {
                            crate::i18n::ko_fmt3("gif_gen_prompt", &self.video_aspect, dur_label, &raw)
                        } else {
                            crate::i18n::ko_fmt3("vid_gen_prompt", &self.video_aspect, dur_label, &raw)
                        }
                    }
                    Locale::En => {
                        if is_gif {
                            format!(
                                "Generate a GIF animation for the following scene.\n- Format: GIF\n- Aspect ratio: {}\n- Duration: {}\n- Scene: {}",
                                self.video_aspect, dur_label, raw
                            )
                        } else {
                            format!(
                                "Generate a video for the following scene.\n- Aspect ratio: {}\n- Duration: {}\n- Scene: {}",
                                self.video_aspect, dur_label, raw
                            )
                        }
                    }
                    Locale::Ja => {
                        if is_gif {
                            format!(
                                "以下のシーンでGIFアニメーションを生成してください。\n- 形式: GIF\n- アスペクト比: {}\n- 長さ: {}\n- シーン説明: {}",
                                self.video_aspect, dur_label, raw
                            )
                        } else {
                            format!(
                                "以下のシーンで動画を生成してください。\n- アスペクト比: {}\n- 長さ: {}\n- シーン説明: {}",
                                self.video_aspect, dur_label, raw
                            )
                        }
                    }
                    Locale::Zh => {
                        if is_gif {
                            format!(
                                "请根据以下场景生成 GIF 动图。\n- 格式: GIF\n- 宽高比: {}\n- 时长: {}\n- 场景描述: {}",
                                self.video_aspect, dur_label, raw
                            )
                        } else {
                            format!(
                                "请根据以下场景生成视频。\n- 宽高比: {}\n- 时长: {}\n- 场景描述: {}",
                                self.video_aspect, dur_label, raw
                            )
                        }
                    }
                    Locale::Ru => {
                        if is_gif {
                            format!(
                                "Создай GIF-анимацию по описанию.\n- Формат: GIF\n- Соотношение сторон: {}\n- Длительность: {}\n- Описание сцены: {}",
                                self.video_aspect, dur_label, raw
                            )
                        } else {
                            format!(
                                "Создай видео по описанию.\n- Соотношение сторон: {}\n- Длительность: {}\n- Описание сцены: {}",
                                self.video_aspect, dur_label, raw
                            )
                        }
                    }
                };
                self.dispatch_prompt(full_prompt, Vec::new())
            }
            Message::StartBotPrompt(bot_id, prompt) => {
                self.reset_for_page_prompt(false);
                self.active_bot_id = Some(bot_id);
                self.dispatch_prompt(prompt, Vec::new())
            }
            Message::StartBotChat(bot_id) => {
                self.reset_chat_state(false);
                self.active_bot_id = Some(bot_id);
                Task::none()
            }
            Message::StartFeaturePrompt(fmode, prompt) => {
                self.reset_for_page_prompt(true);
                self.selected_feature_mode = fmode;
                self.dispatch_prompt(prompt, Vec::new())
            }

            // --- Composer, screen share, microphone, and streaming ---
            Message::SetComposerMode(mode) => {
                if self.composer_mode != mode {
                    self.composer_mode = mode;
                    self.welcome_glow_cache.clear();
                }
                Task::none()
            }
            Message::ToggleTemporary => {
                let next = !self.temporary_chat;
                self.model_menu_open = false;
                if next && self.active_conv_id.is_some() {
                    self.reset_chat_state(true);
                }
                self.active_section = ActiveSection::Chat;
                self.temporary_chat = next;
                Task::none()
            }
            Message::ToggleMessageThoughts(idx) => {
                if let Some(msg) = self.messages.get_mut(idx) {
                    msg.thoughts_expanded = !msg.thoughts_expanded;
                }
                Task::none()
            }
            Message::ToggleMessageTools(idx) => {
                let is_last = idx + 1 == self.messages.len();
                let live_tool_running = is_last
                    && self.is_streaming
                    && !self.remote_status.current_tool.is_empty();
                if let Some(msg) = self.messages.get_mut(idx) {
                    let currently_expanded = msg.tools_expanded.unwrap_or(live_tool_running);
                    msg.tools_expanded = Some(!currently_expanded);
                }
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
