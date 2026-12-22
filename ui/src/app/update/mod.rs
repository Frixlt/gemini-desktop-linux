#![allow(unused_imports)]
mod clipboard_goals;
mod conv_actions;
mod files_clipboard;
mod goals_queue;
mod health_remote;
mod mentions_conv;
mod menus_composer;
mod notebooks_pages;
mod remote_nav;
mod schedules_tools;
mod stream_ctrl;
mod stream_received_bg;
mod stream_received_fg;
mod swarm;
mod tool_cards_files;
mod window_events;

use super::*;
use iced::Task;

impl App {
    pub(crate) fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.update_inner(message);
        self.sync_tray_state();
        task
    }

    fn update_inner(&mut self, msg: Message) -> Task<Message> {
        if let Message::StreamReceived(seq, ev) = msg {
            return self.handle_fg_stream_event(seq, ev);
        }
        let msg = match self.update_window_events(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_health_remote(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_remote_nav(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_menus_composer(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_mentions_conv(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_conv_actions(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_notebooks_pages(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_schedules_tools(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_tool_cards_files(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_files_clipboard(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_clipboard_goals(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_goals_queue(msg) { Ok(t) => return t, Err(m) => m };
        let msg = match self.update_swarm(msg) { Ok(t) => return t, Err(m) => m };
        match self.update_stream_ctrl(msg) {
            Ok(t) => t,
            Err(_) => Task::none(),
        }
    }
}
