#![allow(unused_imports)]
use super::*;
use crate::i18n::t;
use crate::ipc::StreamEvent;
use crate::{capture, goals_panel, ipc};
use std::time::{Duration, Instant};

impl App {
    /// Handles StreamEvent arriving for the active foreground stream `seq`.
    pub(super) fn handle_fg_stream_event(&mut self, seq: u64, ev: StreamEvent) -> Task<Message> {
        if seq != self.stream_seq {
            return self.handle_bg_stream_event(seq, ev);
        }
        match ev {
            StreamEvent::Chunk(ch) => {
                self.apply_chunk(&ch, false);
                if let Some(cid) = self.active_conv_id.clone()
                    && let Some(conf) = ch.confirmation_request.as_ref()
                    && !self.auto_approve_confirmations
                {
                    let (req_id, resp_id) = self
                        .messages
                        .last()
                        .filter(|m| m.role == Role::Model)
                        .map(|m| (m.request_id.clone(), m.response_id.clone()))
                        .unwrap_or_default();
                    let title = self
                        .conversations
                        .iter()
                        .find(|c| c.conversation_id == cid)
                        .map(|c| c.title.clone())
                        .unwrap_or_default();
                    let key = Self::confirmation_dedup_key(&cid, &req_id, &resp_id, conf, 0);
                    self.pending_approval_convs.insert(cid.clone());
                    self.chat_notify.notify_approval_needed(
                        &cid,
                        &title,
                        &key,
                        self.auto_approve_confirmations,
                        self.locale,
                    );
                }
                const STREAM_SCROLL_INTERVAL: Duration = Duration::from_millis(60);
                let now = Instant::now();
                if !self.chat_scrolled_up
                    && self
                        .last_stream_scroll
                        .is_none_or(|prev| now.duration_since(prev) >= STREAM_SCROLL_INTERVAL)
                {
                    self.last_stream_scroll = Some(now);
                    Self::scroll_to_bottom()
                } else {
                    Task::none()
                }
            }
            StreamEvent::Done(ch) => {
                self.apply_chunk(&ch, true);
                self.is_streaming = false;
                self.chat_scrolled_up = false;
                self.stream_abort_handle = None;
                self.cleanup_stream_temp_files();
                if let Some(started) = self.stream_started_at.take() {
                    let dur_ms = started.elapsed().as_millis() as i64;
                    if let Some(last) = self.messages.last_mut().filter(|m| m.role == Role::Model) {
                        last.duration_ms = last.duration_ms.saturating_add(dur_ms);
                        let total_dur_ms = last.duration_ms;
                        let resp_id = last.response_id.clone();
                        let req_id = last.request_id.clone();
                        self.record_turn_duration(&resp_id, &req_id, total_dur_ms);
                    }
                }
                self.last_stream_ended_at = self
                    .active_conv_id
                    .clone()
                    .map(|cid| (cid, Instant::now()));
                let had_attachments = std::mem::take(&mut self.stream_had_attachments);
                let finished_cid = self.active_conv_id.clone();
                if let Some(cid) = finished_cid.as_deref()
                    && let Some(last) = self.messages.last().filter(|m| m.role == Role::Model)
                    && (!last.request_id.is_empty() || !last.response_id.is_empty())
                {
                    self.last_turn_ids.insert(
                        cid.to_string(),
                        (last.request_id.clone(), last.response_id.clone()),
                    );
                }
                let pending_conf = self
                    .messages
                    .last()
                    .filter(|m| m.role == Role::Model)
                    .and_then(|m| {
                        m.confirmation_request
                            .clone()
                            .map(|c| (m.request_id.clone(), m.response_id.clone(), c))
                    });
                if let (Some(cid), Some((req_id, resp_id, conf))) =
                    (finished_cid.clone(), pending_conf)
                {
                    let dedup_key = Self::confirmation_dedup_key(&cid, &req_id, &resp_id, &conf, 0);
                    if self.auto_approve_confirmations
                        && !conf.approve_text.trim().is_empty()
                        && self.auto_approved_response_ids.insert(dedup_key.clone())
                    {
                        self.pending_approval_convs.remove(&cid);
                        return self.dispatch_prompt(conf.approve_text, Vec::new());
                    } else {
                        self.pending_approval_convs.insert(cid.clone());
                        let title = self
                            .conversations
                            .iter()
                            .find(|c| c.conversation_id == cid)
                            .map(|c| c.title.clone())
                            .unwrap_or_default();
                        self.chat_notify.notify_approval_needed(
                            &cid,
                            &title,
                            &dedup_key,
                            self.auto_approve_confirmations,
                            self.locale,
                        );
                    }
                } else if let Some(cid) = finished_cid.as_deref() {
                    self.pending_approval_convs.remove(cid);
                }

                if !self.temporary_chat {
                    let mut tasks = vec![self.reload_conversations(), Self::scroll_to_bottom()];
                    let (needs_turn_refresh, has_generated_or_artifact) = self
                        .messages
                        .last()
                        .filter(|m| m.role == Role::Model)
                        .map(|m| {
                            let has_img_ref = m
                                .raw_text
                                .contains("googleusercontent.com/image_generation_content/");
                            let has_canvas_ref = m
                                .raw_text
                                .contains("googleusercontent.com/immersive_entry_chip/");
                            let needs_refresh = (has_img_ref && m.generated_images.is_empty())
                                || (has_canvas_ref && m.artifacts.is_empty());
                            let has_media = has_img_ref
                                || has_canvas_ref
                                || !m.generated_images.is_empty()
                                || !m.artifacts.is_empty();
                            (needs_refresh, has_media)
                        })
                        .unwrap_or((false, false));

                    if needs_turn_refresh
                        || had_attachments
                        || has_generated_or_artifact
                        || matches!(
                            self.active_section,
                            ActiveSection::Library | ActiveSection::Images
                        )
                    {
                        tasks.push(Task::perform(ipc::list_library(), Message::LibraryLoaded));
                    }
                    if let Some(conv_id) = finished_cid.clone() {
                        if needs_turn_refresh {
                            self.conv_load_seq = self.conv_load_seq.wrapping_add(1);
                            let load_seq = self.conv_load_seq;
                            let id_cb = conv_id.clone();
                            tasks.push(Task::perform(
                                ipc::list_turns(conv_id.clone(), 50),
                                move |res| Message::TurnsLoaded(load_seq, id_cb, res),
                            ));
                        }
                        let last_reply = self
                            .messages
                            .last()
                            .filter(|m| m.role == Role::Model)
                            .map(|m| m.raw_text.clone())
                            .unwrap_or_default();
                        let paused = self.goals.is_paused(&conv_id);
                        let needs_approval = self.pending_approval_convs.contains(&conv_id);
                        let auto_cont_prompt = if let Some(gs) = self.goals.state_for(&conv_id).cloned()
                        {
                            let mut gs_mut = gs;
                            if goals_panel::reply_confirms_goal_verified(&last_reply) {
                                gs_mut.goal_verified = true;
                                self.goals.ensure_mut(&conv_id).goal_verified = true;
                            }
                            if goals_panel::should_auto_continue(&gs_mut, paused, false, needs_approval)
                            {
                                let entry = self.goals.ensure_mut(&conv_id);
                                entry.auto_turns_used = entry.auto_turns_used.saturating_add(1);
                                Some(goals_panel::build_continuation_prompt(entry))
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        if let Some(next_prompt) = auto_cont_prompt {
                            tasks.push(self.dispatch_prompt(next_prompt, Vec::new()));
                        } else {
                            let q_task = self.maybe_dispatch_next_queued(&conv_id);
                            tasks.push(q_task);
                        }
                        if !self.is_streaming
                            && !self.pending_approval_convs.contains(&conv_id)
                            && self.queued.items(&conv_id).is_empty()
                        {
                            let title = self
                                .conversations
                                .iter()
                                .find(|c| c.conversation_id == conv_id)
                                .map(|c| c.title.clone())
                                .unwrap_or_default();
                            self.chat_notify
                                .notify_chat_finished(&conv_id, &title, self.locale);
                        }
                    }
                    Task::batch(tasks)
                } else {
                    Self::scroll_to_bottom()
                }
            }
            StreamEvent::Error(err) => {
                self.flush_dirty_stream_markdown();
                self.is_streaming = false;
                self.stream_abort_handle = None;
                self.stream_had_attachments = false;
                self.stream_started_at = None;
                self.cleanup_stream_temp_files();
                if ipc::is_tos_required_error(&err) {
                    return self.trigger_tos_modal();
                }
                self.error_banner = Some(format!(
                    "{}: {err}",
                    t(self.locale, "Streaming error")
                ));
                Task::none()
            }
        }
    }
}
