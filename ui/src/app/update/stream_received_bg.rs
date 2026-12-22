#![allow(unused_imports)]
use super::*;
use crate::i18n::t;
use crate::ipc::StreamEvent;
use crate::{capture, goals_panel, ipc};
use std::time::{Duration, Instant};

impl App {
    /// Handles StreamEvent arriving for a background (non-active) stream `seq`.
    pub(super) fn handle_bg_stream_event(&mut self, seq: u64, ev: StreamEvent) -> Task<Message> {
        let Some(bg) = self.bg_streams.get_mut(&seq) else {
            return Task::none();
        };
        match ev {
            StreamEvent::Chunk(ch) => {
                if !ch.conversation_id.is_empty() && bg.conv_id.is_none() {
                    bg.conv_id = Some(ch.conversation_id.clone());
                }
                if !ch.request_id.is_empty() {
                    bg.req_id = ch.request_id.clone();
                }
                if !ch.response_id.is_empty() {
                    bg.response_id = ch.response_id.clone();
                }
                if !ch.text.is_empty() {
                    bg.raw_text_len = ch.text.len();
                } else if !ch.delta.is_empty() {
                    bg.raw_text_len += ch.delta.len();
                }
                if let Some(conf) = ch.confirmation_request.clone() {
                    bg.confirmation_request = Some(conf);
                }
                let conv_id = bg.conv_id.clone();
                let req_id = bg.req_id.clone();
                let resp_id = bg.response_id.clone();
                let conf = bg.confirmation_request.clone();
                if let (Some(cid), Some(conf)) = (conv_id, conf)
                    && !self.auto_approve_confirmations
                {
                        self.pending_approval_convs.insert(cid.clone());
                        let title = self
                            .conversations
                            .iter()
                            .find(|c| c.conversation_id == cid)
                            .map(|c| c.title.clone())
                            .unwrap_or_default();
                        let key = Self::confirmation_dedup_key(&cid, &req_id, &resp_id, &conf, 0);
                        self.chat_notify.notify_approval_needed(
                            &cid,
                            &title,
                            &key,
                            self.auto_approve_confirmations,
                            self.locale,
                        );
                }
                Task::none()
            }
            StreamEvent::Done(ch) => {
                let Some(mut bg) = self.bg_streams.remove(&seq) else {
                    return Task::none();
                };
                for path in bg.temp_files.drain(..) {
                    capture::remove_managed_media_file(&path);
                }
                if !ch.conversation_id.is_empty() && bg.conv_id.is_none() {
                    bg.conv_id = Some(ch.conversation_id.clone());
                }
                if !ch.request_id.is_empty() {
                    bg.req_id = ch.request_id.clone();
                }
                if !ch.response_id.is_empty() {
                    bg.response_id = ch.response_id.clone();
                }
                if let Some(conf) = ch.confirmation_request.clone() {
                    bg.confirmation_request = Some(conf);
                }
                if let Some(started) = bg.started_at {
                    let dur_ms = started.elapsed().as_millis() as i64;
                    self.record_turn_duration(&bg.response_id, &bg.req_id, dur_ms);
                }
                let Some(cid) = bg.conv_id.clone() else {
                    return self.reload_conversations();
                };
                if !bg.req_id.is_empty() || !bg.response_id.is_empty() {
                    self.last_turn_ids
                        .insert(cid.clone(), (bg.req_id.clone(), bg.response_id.clone()));
                }
                let conv_title = self
                    .conversations
                    .iter()
                    .find(|c| c.conversation_id == cid)
                    .map(|c| c.title.clone())
                    .unwrap_or_default();

                if let Some(conf) = bg.confirmation_request.clone() {
                    let dedup_key =
                        Self::confirmation_dedup_key(&cid, &bg.req_id, &bg.response_id, &conf, 0);
                    if self.auto_approve_confirmations
                        && !conf.approve_text.trim().is_empty()
                        && self.auto_approved_response_ids.insert(dedup_key.clone())
                    {
                        self.pending_approval_convs.remove(&cid);
                        let approve = conf.approve_text.clone();
                        let t1 = self.dispatch_background_prompt(
                            cid,
                            bg.req_id,
                            bg.response_id,
                            approve,
                            Vec::new(),
                            bg.is_agent,
                            bg.is_monothread,
                            bg.bot_id,
                            bg.project_id,
                        );
                        return Task::batch([self.reload_conversations(), t1]);
                    } else {
                        self.pending_approval_convs.insert(cid.clone());
                        self.chat_notify.notify_approval_needed(
                            &cid,
                            &conv_title,
                            &dedup_key,
                            self.auto_approve_confirmations,
                            self.locale,
                        );
                        return self.reload_conversations();
                    }
                }

                for c in &mut self.conversations {
                    if c.conversation_id == cid {
                        c.in_progress = false;
                    }
                }
                self.pending_approval_convs.remove(&cid);
                let mut tasks = vec![self.reload_conversations()];
                if self.active_conv_id.as_deref() == Some(cid.as_str()) {
                    self.conv_load_seq = self.conv_load_seq.wrapping_add(1);
                    let load_seq = self.conv_load_seq;
                    let id_cb = cid.clone();
                    tasks.push(Task::perform(ipc::list_turns(cid.clone(), 50), move |res| {
                        Message::TurnsLoaded(load_seq, id_cb, res)
                    }));
                }
                let q_task = self.maybe_dispatch_next_queued(&cid);
                tasks.push(q_task);
                if !self.has_bg_stream_for_conv(&cid) && self.queued.items(&cid).is_empty() {
                    self.chat_notify
                        .notify_chat_finished(&cid, &conv_title, self.locale);
                }
                Task::batch(tasks)
            }
            StreamEvent::Error(_err) => {
                if let Some(mut bg) = self.bg_streams.remove(&seq) {
                    for path in bg.temp_files.drain(..) {
                        capture::remove_managed_media_file(&path);
                    }
                    if let Some(cid) = bg.conv_id.as_deref() {
                        for c in &mut self.conversations {
                            if c.conversation_id == cid {
                                c.in_progress = false;
                            }
                        }
                    }
                }
                self.reload_conversations()
            }
        }
    }
}
