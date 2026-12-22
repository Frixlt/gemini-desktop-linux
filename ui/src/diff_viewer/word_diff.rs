use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use crate::ipc_inspector::DiffLine;

/// Skip expensive O(M*N) word-level LCS on very long lines or huge hunks (e.g. 500k-line diffs).
const MAX_WORD_DIFF_LINE_CHARS: usize = 240;
const MAX_WORD_DIFF_HUNK_LINES: usize = 300;
const MAX_WORD_CACHE_ENTRIES: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffSpan {
    pub text: String,
    pub emphasized: bool,
}

thread_local! {
    static HUNK_WORD_CACHE: RefCell<HashMap<u64, Vec<Option<Vec<DiffSpan>>>>> =
        RefCell::new(HashMap::new());
}

/// Tokenize a line into words, whitespace runs, and punctuation so word-level diffs
/// highlight exact changed identifiers/literals without splitting inside words.
fn tokenize_words(line: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = line[i..].chars().next().unwrap();
        let start = i;
        if ch.is_alphanumeric() || ch == '_' {
            while i < bytes.len() {
                let c = line[i..].chars().next().unwrap();
                if c.is_alphanumeric() || c == '_' {
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
        } else if ch.is_whitespace() {
            while i < bytes.len() {
                let c = line[i..].chars().next().unwrap();
                if c.is_whitespace() {
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
        } else {
            i += ch.len_utf8();
        }
        tokens.push(&line[start..i]);
    }
    tokens
}

/// Compute word-level inline diff spans for a paired deletion + addition line.
pub(crate) fn compute_word_diff(old_line: &str, new_line: &str) -> (Vec<DiffSpan>, Vec<DiffSpan>) {
    if old_line.len() > MAX_WORD_DIFF_LINE_CHARS || new_line.len() > MAX_WORD_DIFF_LINE_CHARS {
        return (
            vec![DiffSpan {
                text: old_line.to_string(),
                emphasized: true,
            }],
            vec![DiffSpan {
                text: new_line.to_string(),
                emphasized: true,
            }],
        );
    }
    let a = tokenize_words(old_line);
    let b = tokenize_words(new_line);
    if a.len() * b.len() > 25_000 {
        return (
            vec![DiffSpan {
                text: old_line.to_string(),
                emphasized: true,
            }],
            vec![DiffSpan {
                text: new_line.to_string(),
                emphasized: true,
            }],
        );
    }

    let m = a.len();
    let n = b.len();
    let mut dp = vec![vec![0u16; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            if a[i] == b[j] {
                dp[i][j] = dp[i + 1][j + 1] + 1;
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }

    let mut old_spans: Vec<DiffSpan> = Vec::new();
    let mut new_spans: Vec<DiffSpan> = Vec::new();
    let push_span = |out: &mut Vec<DiffSpan>, tok: &str, emph: bool| {
        if let Some(last) = out.last_mut()
            && last.emphasized == emph
        {
            last.text.push_str(tok);
        } else {
            out.push(DiffSpan {
                text: tok.to_string(),
                emphasized: emph,
            });
        }
    };

    let (mut i, mut j) = (0, 0);
    while i < m && j < n {
        if a[i] == b[j] {
            push_span(&mut old_spans, a[i], false);
            push_span(&mut new_spans, b[j], false);
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            push_span(&mut old_spans, a[i], true);
            i += 1;
        } else {
            push_span(&mut new_spans, b[j], true);
            j += 1;
        }
    }
    while i < m {
        push_span(&mut old_spans, a[i], true);
        i += 1;
    }
    while j < n {
        push_span(&mut new_spans, b[j], true);
        j += 1;
    }
    (old_spans, new_spans)
}

fn hunk_cache_key(path: &str, hunk_idx: usize, lines: &[DiffLine]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    hunk_idx.hash(&mut h);
    lines.len().hash(&mut h);
    if let Some(first) = lines.first() {
        first.text.hash(&mut h);
    }
    if let Some(last) = lines.last() {
        last.text.hash(&mut h);
    }
    h.finish()
}

/// Cached word-level highlights for a hunk so redraws never re-run LCS per frame.
pub(super) fn compute_hunk_word_highlights_cached(
    path: &str,
    hunk_idx: usize,
    lines: &[DiffLine],
) -> Vec<Option<Vec<DiffSpan>>> {
    if lines.len() > MAX_WORD_DIFF_HUNK_LINES {
        return vec![None; lines.len()];
    }
    let key = hunk_cache_key(path, hunk_idx, lines);
    if let Some(hit) = HUNK_WORD_CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }

    let mut result: Vec<Option<Vec<DiffSpan>>> = vec![None; lines.len()];
    let mut i = 0;
    while i < lines.len() {
        if lines[i].kind != "del" {
            i += 1;
            continue;
        }
        let del_start = i;
        while i < lines.len() && lines[i].kind == "del" {
            i += 1;
        }
        let del_end = i;
        let add_start = i;
        while i < lines.len() && lines[i].kind == "add" {
            i += 1;
        }
        let add_end = i;
        let pair_count = (del_end - del_start).min(add_end - add_start);
        for k in 0..pair_count {
            let (old_s, new_s) =
                compute_word_diff(&lines[del_start + k].text, &lines[add_start + k].text);
            result[del_start + k] = Some(old_s);
            result[add_start + k] = Some(new_s);
        }
    }

    HUNK_WORD_CACHE.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() >= MAX_WORD_CACHE_ENTRIES {
            map.clear();
        }
        map.insert(key, result.clone());
    });
    result
}
