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
                let target_norm = if raw.is_empty() || raw.eq_ignore_ascii_case("default") || raw == "1" {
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
                Ok(Task::none())
            }
            Message::ToggleSwarmDemo => {
                self.swarm.demo_mode = !self.swarm.demo_mode;
                if self.swarm.demo_mode {
                    self.swarm.active_tab = crate::swarm_panel::SwarmTab::Hive;
                    self.swarm.error = None;
                }
                Ok(Task::none())
            }
            Message::SwarmAnimTick => {
                self.swarm.anim_phase = (self.swarm.anim_phase + 0.033) % 10000.0;
                Ok(Task::none())
            }
            Message::SetSwarmChannelFilter(ch) => {
                self.swarm.channel_filter = ch;
                Ok(Task::none())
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
                        self.swarm.error = None;
                        self.swarm.snapshot = Some(*snap);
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
            other => Err(other),
        }
    }
}
