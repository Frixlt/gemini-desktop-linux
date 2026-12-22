#![allow(unused_imports)]
use super::*;

pub(super) const SUBAGENT_COLLAPSED_CAP: usize = 5;

/// Strip the `[Workspace context] The user's current project directory is ...` boilerplate prefix.
pub(crate) fn strip_workspace_context_prefix(raw: &str) -> &str {
    let trimmed = raw.trim();
    let Some(after) = trimmed.strip_prefix("[Workspace context]") else {
        return trimmed;
    };
    let rest = after.trim_start();
    // Extract the actual prompt if it follows "Treat it as the working directory: ... against it."
    if let Some(idx) = rest.find("against it.") {
        let tail = rest[idx + "against it.".len()..].trim();
        if !tail.is_empty() {
            return tail;
        }
    }
    // If the title is truncated (`[Workspace context] The user's current project direct...`), return empty to use fallback.
    if rest.starts_with("The user's current project") {
        return "";
    }
    rest
}

pub(super) fn subagent_status_rank(c: &ConversationSummary) -> u8 {
    if c.is_state_running() || c.in_progress {
        0
    } else if c.is_state_waiting_for_user() {
        1
    } else {
        2
    }
}

pub(super) fn title_topic_tokens(title: &str) -> Vec<String> {
    const STOPWORDS: &[&str] = &[
        "the",
        "and",
        "for",
        "with",
        "from",
        "task",
        "chat",
        "audit",
        "project",
        "branch",
        "into",
        "about",
        "workspace",
        "context",
        "user",
        "current",
        "directory",
        "treat",
        "working",
        "relative",
        "paths",
        "against",
        "home",
        "projects",
        "files",
        "command",
        "tools",
        "pass",
        "resolve",
        "аудит",
        "проект",
        "проекта",
        "репозитория",
        "репозиторий",
        "компонентов",
        "безопасности",
        "исправлений",
        "ветвь",
        "задача",
        "доработка",
        "функционала",
        "полный",
        "анализ",
        "для",
        "или",
        "под",
        "без",
        "над",
        "про",
        "как",
        "что",
        "это",
        "при",
        "после",
        "через",
        "все",
        "его",
        "еще",
        "ещё",
        "только",
    ];
    let clean = strip_workspace_context_prefix(title);
    clean
        .split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_lowercase())
        .filter(|w| w.chars().count() >= 3 && !STOPWORDS.contains(&w.as_str()))
        .collect()
}

pub(crate) fn group_subagents_into_folders<'a>(
    filtered: &[&'a ConversationSummary],
) -> (
    Vec<&'a ConversationSummary>,
    std::collections::HashMap<&'a str, Vec<&'a ConversationSummary>>,
    Vec<&'a ConversationSummary>,
) {
    let mut parents: Vec<&'a ConversationSummary> = Vec::new();
    let mut subagents: Vec<&'a ConversationSummary> = Vec::new();
    for &c in filtered {
        if c.is_subagent_conversation() {
            subagents.push(c);
        } else {
            parents.push(c);
        }
    }

    let parent_tokens: Vec<(&'a str, Vec<String>, bool)> = parents
        .iter()
        .map(|p| {
            (
                p.conversation_id.as_str(),
                title_topic_tokens(&p.title),
                p.is_agent_conversation(),
            )
        })
        .collect();

    let mut by_parent: std::collections::HashMap<&'a str, Vec<&'a ConversationSummary>> =
        std::collections::HashMap::new();
    let mut orphans: Vec<&'a ConversationSummary> = Vec::new();

    for sub in subagents {
        // 1. Точное совпадение по parent_conversation_id (branched_from или local-subagent MCP).
        if !sub.parent_conversation_id.is_empty()
            && let Some(p) = parents
                .iter()
                .find(|p| p.conversation_id == sub.parent_conversation_id)
        {
            by_parent
                .entry(p.conversation_id.as_str())
                .or_default()
                .push(sub);
            continue;
        }

        // 2. Match branched conversations like "Branch • <parent title>".
        let clean_sub_title = strip_workspace_context_prefix(&sub.title);
        let branch_stem = clean_sub_title
            .strip_prefix("Ветвь • ")
            .or_else(|| clean_sub_title.strip_prefix("Branch • "))
            .or_else(|| crate::i18n::strip_localized_branch_prefix(clean_sub_title))
            .map(str::trim);
        if let Some(stem) = branch_stem
            && !stem.is_empty()
            && let Some(p) = parents.iter().find(|p| {
                let pt = strip_workspace_context_prefix(&p.title);
                !pt.is_empty() && (pt.starts_with(stem) || stem.starts_with(pt))
            })
        {
            by_parent
                .entry(p.conversation_id.as_str())
                .or_default()
                .push(sub);
            continue;
        }

        // 3. Attach only to the closest agent parent chat by matching key topic tokens (e.g., ucc, gemini).
        let sub_tokens = title_topic_tokens(&sub.title);
        let mut best_parent: Option<&'a str> = None;
        let mut best_score: usize = 0;
        for (pid, ptoks, is_agent_parent) in &parent_tokens {
            if !*is_agent_parent || sub_tokens.is_empty() || ptoks.is_empty() {
                continue;
            }
            let overlap = sub_tokens.iter().filter(|t| ptoks.contains(t)).count();
            if overlap > 0 {
                let score = overlap * 10;
                if score > best_score {
                    best_score = score;
                    best_parent = Some(*pid);
                }
            }
        }

        if let Some(pid) = best_parent {
            by_parent.entry(pid).or_default().push(sub);
        } else {
            orphans.push(sub);
        }
    }

    let sort_subagents = |list: &mut Vec<&'a ConversationSummary>| {
        list.sort_by(|a, b| {
            subagent_status_rank(a)
                .cmp(&subagent_status_rank(b))
                .then_with(|| b.timestamp_unix.cmp(&a.timestamp_unix))
        });
    };
    for kids in by_parent.values_mut() {
        sort_subagents(kids);
    }
    sort_subagents(&mut orphans);

    (parents, by_parent, orphans)
}

