use super::*;
use crate::ipc_swarm;
use iced::Task;

impl App {
    #[allow(clippy::result_large_err)]
    pub(super) fn update_swarm(&mut self, msg: Message) -> Result<Task<Message>, Message> {
        match msg {
            Message::ToggleSwarmPanel => {
                self.swarm.open = !self.swarm.open;
                if self.swarm.open {
                    self.swarm.loading = true;
                    self.swarm.error = None;
                    let mut tasks = vec![Task::perform(
                        ipc_swarm::list_swarms(),
                        Message::SwarmsListLoaded,
                    )];
                    if let Some(sid) = self.swarm.selected_swarm_id.clone() {
                        tasks.push(Task::perform(
                            ipc_swarm::get_swarm_snapshot(sid),
                            |r| Message::SwarmSnapshotLoaded(r.map(Box::new)),
                        ));
                    }
                    return Ok(Task::batch(tasks));
                }
                Ok(Task::none())
            }
            Message::CloseSwarmPanel => {
                self.swarm.open = false;
                Ok(Task::none())
            }
            Message::RefreshSwarm => {
                self.swarm.loading = true;
                self.swarm.error = None;
                let mut tasks = vec![Task::perform(
                    ipc_swarm::list_swarms(),
                    Message::SwarmsListLoaded,
                )];
                if let Some(sid) = self.swarm.selected_swarm_id.clone() {
                    tasks.push(Task::perform(
                        ipc_swarm::get_swarm_snapshot(sid),
                        |r| Message::SwarmSnapshotLoaded(r.map(Box::new)),
                    ));
                }
                Ok(Task::batch(tasks))
            }
            Message::SelectSwarm(sid) => {
                self.swarm.selected_swarm_id = Some(sid.clone());
                self.swarm.channel_filter = None;
                self.swarm.board_scroll_paused = false;
                self.swarm.replay_active = false;
                self.swarm.replay_playing = false;
                self.swarm.replay_cursor = 0.0;
                self.swarm.loading = true;
                self.swarm.error = None;
                Ok(Task::perform(
                    ipc_swarm::get_swarm_snapshot(sid),
                    |r| Message::SwarmSnapshotLoaded(r.map(Box::new)),
                ))
            }
            Message::OpenSwarmMemberConversation {
                profile,
                conversation_id,
                title,
            } => {
                let raw = profile.trim();
                let target_norm =
                    if raw.is_empty() || raw.eq_ignore_ascii_case("default") || raw == "1" {
                        None
                    } else {
                        crate::ipc::normalize_profile(raw).unwrap_or(None)
                    };
                if target_norm == self.active_profile {
                    return Ok(self.update_inner(Message::SelectConversation(
                        conversation_id,
                        title,
                    )));
                }
                let switch_name = target_norm.unwrap_or_else(|| "default".to_string());
                self.pending_open_conv = Some((conversation_id, title));
                Ok(self.update_inner(Message::SwitchAccount(switch_name)))
            }
            Message::SetSwarmTab(tab) => {
                self.swarm.active_tab = tab;
                if tab == crate::swarm_panel::SwarmTab::Board && !self.swarm.board_scroll_paused {
                    return Ok(iced::widget::operation::snap_to(
                        crate::swarm_panel::SWARM_BOARD_SCROLL_ID,
                        iced::widget::operation::RelativeOffset::END,
                    ));
                }
                Ok(Task::none())
            }
            Message::ToggleSwarmDemo => {
                self.swarm.demo_mode = !self.swarm.demo_mode;
                if self.swarm.demo_mode {
                    self.swarm.active_tab = crate::swarm_panel::SwarmTab::Hive;
                    self.swarm.error = None;
                    self.swarm.replay_active = true;
                    self.swarm.replay_playing = true;
                    self.swarm.replay_cursor = 0.0;
                    self.swarm.ensure_demo_markdown();
                } else {
                    self.swarm.replay_active = false;
                    self.swarm.replay_playing = false;
                    self.swarm.replay_cursor = 0.0;
                }
                Ok(Task::none())
            }
            Message::ToggleSwarmHiveShowAll => {
                self.swarm.hive_show_all = !self.swarm.hive_show_all;
                Ok(Task::none())
            }
            Message::ToggleSwarmReplay => {
                let max_seq = self.swarm.active_max_seq();
                if !self.swarm.replay_active {
                    self.swarm.replay_active = true;
                    self.swarm.replay_playing = true;
                    self.swarm.replay_cursor = 0.0;
                } else if self.swarm.replay_playing {
                    self.swarm.replay_playing = false;
                } else {
                    if self.swarm.replay_cursor >= max_seq + 0.6 {
                        self.swarm.replay_cursor = 0.0;
                    }
                    self.swarm.replay_playing = true;
                }
                Ok(Task::none())
            }
            Message::ExitSwarmReplay => {
                self.swarm.replay_active = false;
                self.swarm.replay_playing = false;
                self.swarm.replay_cursor = 0.0;
                Ok(Task::none())
            }
            Message::SeekSwarmReplay(pos) => {
                self.swarm.replay_active = true;
                self.swarm.replay_playing = false;
                self.swarm.replay_cursor = pos.max(0.0);
                Ok(Task::none())
            }
            Message::ExportSwarmVideo => {
                if self.swarm.exporting_video {
                    return Ok(Task::none());
                }
                let snap = if self.swarm.demo_mode {
                    Some(crate::swarm_viz::build_demo_snapshot(self.swarm.anim_phase))
                } else {
                    self.swarm.snapshot.clone()
                };
                let Some(snap) = snap else {
                    self.show_toast("No active swarm to export");
                    return Ok(Task::none());
                };
                self.swarm.exporting_video = true;
                self.swarm.error = None;
                self.show_toast("Exporting Swarm MP4...");
                Ok(Task::perform(
                    crate::swarm_export::export_swarm_replay_mp4(snap),
                    Message::SwarmVideoExported,
                ))
            }
            Message::SwarmVideoExported(res) => {
                self.swarm.exporting_video = false;
                match res {
                    Ok(path) => {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        self.swarm.last_export_path = Some(path);
                        self.show_toast(format!("Exported: {name}"));
                    }
                    Err(e) => {
                        self.swarm.error = Some(e);
                    }
                }
                Ok(Task::none())
            }
            Message::SwarmAnimTick => {
                self.swarm.anim_phase = (self.swarm.anim_phase + 0.033) % 10000.0;
                if self.swarm.replay_active && self.swarm.replay_playing {
                    let max_seq = self.swarm.active_max_seq();
                    let dur = crate::swarm_viz::replay_duration_secs(max_seq);
                    let seq_per_sec = (max_seq + 0.8) / dur.max(1.0);
                    self.swarm.replay_cursor += 0.033 * seq_per_sec;
                    if self.swarm.replay_cursor >= max_seq + 0.8 {
                        self.swarm.replay_cursor = max_seq + 0.8;
                        self.swarm.replay_playing = false;
                    }
                }
                Ok(Task::none())
            }
            Message::SetSwarmChannelFilter(ch) => {
                self.swarm.channel_filter = ch;
                if !self.swarm.board_scroll_paused {
                    return Ok(iced::widget::operation::snap_to(
                        crate::swarm_panel::SWARM_BOARD_SCROLL_ID,
                        iced::widget::operation::RelativeOffset::END,
                    ));
                }
                Ok(Task::none())
            }
            Message::SwarmBoardScrolled(vp) => {
                let overflow = vp.content_bounds().height > vp.bounds().height + 24.0;
                if overflow {
                    self.swarm.board_scroll_paused = vp.relative_offset().y < 0.985;
                } else {
                    self.swarm.board_scroll_paused = false;
                }
                Ok(Task::none())
            }
            Message::SwarmBoardJumpToLatest => {
                self.swarm.board_scroll_paused = false;
                Ok(iced::widget::operation::snap_to(
                    crate::swarm_panel::SWARM_BOARD_SCROLL_ID,
                    iced::widget::operation::RelativeOffset::END,
                ))
            }
            Message::SwarmPostDraftChanged(val) => {
                self.swarm.post_draft = val;
                Ok(Task::none())
            }
            Message::SubmitSwarmPost => {
                let text = self.swarm.post_draft.trim().to_string();
                let Some(sid) = self.swarm.selected_swarm_id.clone() else {
                    return Ok(Task::none());
                };
                if text.is_empty() || self.swarm.posting {
                    return Ok(Task::none());
                }
                self.swarm.posting = true;
                self.swarm.error = None;
                let ch = self.swarm.active_channel_for_post();
                Ok(Task::perform(
                    ipc_swarm::post_swarm_message(sid, ch, text),
                    Message::SwarmPostFinished,
                ))
            }
            Message::StopActiveSwarm => {
                let Some(sid) = self.swarm.selected_swarm_id.clone() else {
                    return Ok(Task::none());
                };
                if self.swarm.stopping {
                    return Ok(Task::none());
                }
                self.swarm.stopping = true;
                self.swarm.error = None;
                Ok(Task::perform(
                    ipc_swarm::stop_swarm(sid, "Stopped from Gemini UI".to_string()),
                    Message::SwarmStopFinished,
                ))
            }
            Message::SwarmsListLoaded(res) => {
                self.swarm.loading = false;
                match res {
                    Ok(list) => {
                        self.swarm.error = None;
                        let need_select = self.swarm.selected_swarm_id.as_ref().is_none_or(|cur| {
                            !list.swarms.iter().any(|s| &s.swarm_id == cur)
                        });
                        if need_select {
                            self.swarm.selected_swarm_id =
                                list.swarms.first().map(|s| s.swarm_id.clone());
                        }
                        self.swarm.list = list;
                        if let Some(sid) = self.swarm.selected_swarm_id.clone() {
                            return Ok(Task::perform(
                                ipc_swarm::get_swarm_snapshot(sid),
                                |r| Message::SwarmSnapshotLoaded(r.map(Box::new)),
                            ));
                        } else {
                            self.swarm.snapshot = None;
                        }
                    }
                    Err(e) => {
                        self.swarm.error = Some(e);
                    }
                }
                Ok(Task::none())
            }
            Message::SwarmSnapshotLoaded(res) => {
                self.swarm.loading = false;
                match res {
                    Ok(snap) => {
                        let prev_len = self
                            .swarm
                            .snapshot
                            .as_ref()
                            .map(|s| s.messages.len())
                            .unwrap_or(0);
                        let new_len = snap.messages.len();
                        self.swarm.error = None;
                        self.swarm.ingest_snapshot_events(&snap);
                        self.swarm.snapshot = Some(*snap);
                        if self.swarm.active_tab == crate::swarm_panel::SwarmTab::Board
                            && !self.swarm.board_scroll_paused
                            && new_len > prev_len
                        {
                            return Ok(iced::widget::operation::snap_to(
                                crate::swarm_panel::SWARM_BOARD_SCROLL_ID,
                                iced::widget::operation::RelativeOffset::END,
                            ));
                        }
                    }
                    Err(e) => {
                        self.swarm.error = Some(e);
                    }
                }
                Ok(Task::none())
            }
            Message::SwarmPostFinished(res) => {
                self.swarm.posting = false;
                match res {
                    Ok(sid) => {
                        self.swarm.post_draft.clear();
                        self.swarm.error = None;
                        return Ok(Task::perform(
                            ipc_swarm::get_swarm_snapshot(sid),
                            |r| Message::SwarmSnapshotLoaded(r.map(Box::new)),
                        ));
                    }
                    Err(e) => {
                        self.swarm.error = Some(e);
                    }
                }
                Ok(Task::none())
            }
            Message::SwarmStopFinished(res) => {
                self.swarm.stopping = false;
                match res {
                    Ok(sid) => {
                        self.swarm.error = None;
                        self.show_toast("Swarm stopped");
                        return Ok(Task::batch(vec![
                            Task::perform(ipc_swarm::list_swarms(), Message::SwarmsListLoaded),
                            Task::perform(
                                ipc_swarm::get_swarm_snapshot(sid),
                                |r| Message::SwarmSnapshotLoaded(r.map(Box::new)),
                            ),
                        ]));
                    }
                    Err(e) => {
                        self.swarm.error = Some(e);
                    }
                }
                Ok(Task::none())
            }
            Message::OpenDeleteSwarmConfirm(sid) => {
                let mut unique_chats = std::collections::HashSet::new();
                if let Some(snap) = self.swarm.snapshot.as_ref().filter(|s| s.swarm_id == sid) {
                    for m in &snap.members {
                        let cid = m.conversation_id.trim();
                        if !cid.is_empty() {
                            let prof = if m.profile.trim().is_empty() {
                                "default"
                            } else {
                                m.profile.trim()
                            };
                            unique_chats.insert((prof.to_string(), cid.to_string()));
                        }
                    }
                }
                self.swarm.delete_confirm_swarm_id = Some(sid);
                self.swarm.delete_confirm_chat_count = unique_chats.len();
                self.swarm.delete_confirm_include_chats = false;
                self.swarm.deleting_swarm = false;
                self.swarm.error = None;
                Ok(Task::none())
            }
            Message::CancelDeleteSwarm => {
                if !self.swarm.deleting_swarm {
                    self.swarm.delete_confirm_swarm_id = None;
                    self.swarm.delete_confirm_include_chats = false;
                    self.swarm.delete_confirm_chat_count = 0;
                }
                Ok(Task::none())
            }
            Message::ToggleDeleteSwarmChats => {
                if !self.swarm.deleting_swarm {
                    self.swarm.delete_confirm_include_chats =
                        !self.swarm.delete_confirm_include_chats;
                }
                Ok(Task::none())
            }
            Message::ConfirmDeleteSwarm => {
                if self.swarm.deleting_swarm {
                    return Ok(Task::none());
                }
                let Some(sid) = self.swarm.delete_confirm_swarm_id.clone() else {
                    return Ok(Task::none());
                };
                let delete_chats = self.swarm.delete_confirm_include_chats;
                self.swarm.deleting_swarm = true;
                self.swarm.error = None;
                Ok(Task::perform(
                    ipc_swarm::delete_swarm(sid, delete_chats),
                    Message::SwarmDeleteFinished,
                ))
            }
            Message::SwarmDeleteFinished(res) => {
                self.swarm.deleting_swarm = false;
                match res {
                    Ok(resp) => {
                        self.swarm.delete_confirm_swarm_id = None;
                        self.swarm.delete_confirm_include_chats = false;
                        self.swarm.delete_confirm_chat_count = 0;
                        self.swarm.error = None;
                        if self.swarm.selected_swarm_id.as_deref() == Some(resp.swarm_id.as_str()) {
                            self.swarm.selected_swarm_id = None;
                            self.swarm.snapshot = None;
                        }
                        self.swarm.known_swarms.remove(&resp.swarm_id);
                        self.swarm.known_msg_seqs.remove(&resp.swarm_id);
                        self.swarm.msg_flight_starts.remove(&resp.swarm_id);
                        self.swarm.prev_member_states.remove(&resp.swarm_id);
                        self.swarm.wake_bursts.remove(&resp.swarm_id);
                        self.swarm
                            .parsed_board_md
                            .retain(|(sid, _), _| sid != &resp.swarm_id);

                        let toast_msg = if resp.deleted_chats > 0 && resp.failed_chats > 0 {
                            format!(
                                "Сессия «{}» удалена (чатов удалено: {}, ошибок: {})",
                                resp.swarm_id, resp.deleted_chats, resp.failed_chats
                            )
                        } else if resp.deleted_chats > 0 {
                            format!(
                                "Сессия «{}» удалена вместе с чатами ({})",
                                resp.swarm_id, resp.deleted_chats
                            )
                        } else if resp.failed_chats > 0 {
                            format!(
                                "Сессия «{}» удалена (не удалось удалить чатов: {})",
                                resp.swarm_id, resp.failed_chats
                            )
                        } else {
                            format!("Сессия «{}» удалена", resp.swarm_id)
                        };
                        self.show_toast(&toast_msg);

                        let mut tasks = vec![Task::perform(
                            ipc_swarm::list_swarms(),
                            Message::SwarmsListLoaded,
                        )];
                        if resp.deleted_chats > 0 {
                            tasks.push(Task::perform(
                                crate::ipc::list_conversations(60),
                                Message::ConversationsLoaded,
                            ));
                        }
                        return Ok(Task::batch(tasks));
                    }
                    Err(e) => {
                        self.swarm.error = Some(e.clone());
                        self.show_toast(format!("Ошибка удаления сессии: {e}"));
                    }
                }
                Ok(Task::none())
            }
            other => Err(other),
        }
    }
}
