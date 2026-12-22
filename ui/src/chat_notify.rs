use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::i18n::{Locale, t};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedNotifyConfig {
    #[serde(default)]
    default_enabled: bool,
    #[serde(default)]
    overrides: HashMap<String, bool>,
}

#[derive(Debug, Default)]
pub struct ChatNotifyState {
    pub default_enabled: bool,
    pub overrides: HashMap<String, bool>,
    pub notified_approvals: HashSet<String>,
    /// Tracks which watched conversations were previously observed as running
    /// so sidebar poll transitions (running -> idle) can trigger completion alerts.
    pub observed_running: HashSet<String>,
    #[cfg(test)]
    pub test_log: std::sync::Mutex<Vec<(String, String)>>,
}

impl ChatNotifyState {
    pub fn load() -> Self {
        let mut st = Self::default();
        if let Some(path) = config_path()
            && let Ok(bytes) = std::fs::read(path)
        {
            if let Ok(cfg) = serde_json::from_slice::<PersistedNotifyConfig>(&bytes) {
                st.default_enabled = cfg.default_enabled;
                st.overrides = cfg
                    .overrides
                    .into_iter()
                    .filter(|(k, _)| !k.is_empty())
                    .collect();
            } else if let Ok(list) = serde_json::from_slice::<Vec<String>>(&bytes) {
                for cid in list.into_iter().filter(|s| !s.is_empty()) {
                    st.overrides.insert(cid, true);
                }
            }
        }
        st
    }

    pub fn is_enabled(&self, conv_id: &str) -> bool {
        if conv_id.is_empty() {
            return false;
        }
        self.overrides
            .get(conv_id)
            .copied()
            .unwrap_or(self.default_enabled)
    }

    pub fn toggle(&mut self, conv_id: &str) -> bool {
        if conv_id.is_empty() {
            return false;
        }
        let next = !self.is_enabled(conv_id);
        if next == self.default_enabled {
            self.overrides.remove(conv_id);
        } else {
            self.overrides.insert(conv_id.to_string(), next);
        }
        if !next {
            self.observed_running.remove(conv_id);
        }
        self.persist();
        next
    }

    pub fn set_default_enabled(&mut self, enabled: bool) {
        self.default_enabled = enabled;
        self.overrides.retain(|_, v| *v != enabled);
        if !enabled {
            let still_on: HashSet<String> = self
                .observed_running
                .iter()
                .filter(|cid| self.is_enabled(cid))
                .cloned()
                .collect();
            self.observed_running = still_on;
        }
        self.persist();
    }

    pub fn clear_approval_dedup(&mut self, conv_id: &str) {
        let prefix = format!("{conv_id}:");
        self.notified_approvals.retain(|k| !k.starts_with(&prefix));
    }

    pub fn notify_chat_finished(&mut self, conv_id: &str, conv_title: &str, loc: Locale) {
        if !self.is_enabled(conv_id) {
            return;
        }
        self.observed_running.remove(conv_id);
        self.clear_approval_dedup(conv_id);
        let title = if conv_title.trim().is_empty() {
            "Gemini".to_string()
        } else {
            format!("Gemini — {}", conv_title.trim())
        };
        let body = t(loc, "Chat finished working").to_string();
        self.emit(&title, &body);
    }

    pub fn notify_approval_needed(
        &mut self,
        conv_id: &str,
        conv_title: &str,
        approval_key: &str,
        auto_allow_enabled: bool,
        loc: Locale,
    ) {
        if auto_allow_enabled || !self.is_enabled(conv_id) {
            return;
        }
        let dedup = format!("{conv_id}:{approval_key}");
        if !self.notified_approvals.insert(dedup) {
            return;
        }
        let title = if conv_title.trim().is_empty() {
            "Gemini".to_string()
        } else {
            format!("Gemini — {}", conv_title.trim())
        };
        let body = t(loc, "Approval required to continue").to_string();
        self.emit(&title, &body);
    }

    fn emit(&self, title: &str, body: &str) {
        #[cfg(test)]
        {
            if let Ok(mut guard) = self.test_log.lock() {
                guard.push((title.to_string(), body.to_string()));
            }
        }
        #[cfg(not(test))]
        {
            let _ = std::process::Command::new("notify-send")
                .args(["--app-name=Gemini", title, body])
                .spawn();
        }
    }

    fn persist(&self) {
        #[cfg(not(test))]
        if let Some(path) = config_path() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let cfg = PersistedNotifyConfig {
                default_enabled: self.default_enabled,
                overrides: self.overrides.clone(),
            };
            if let Ok(bytes) = serde_json::to_vec_pretty(&cfg) {
                let _ = std::fs::write(path, bytes);
            }
        }
    }
}

fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("gemini-remote").join("chat_notify.json"))
}
