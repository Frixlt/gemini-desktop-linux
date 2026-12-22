#![allow(unused_imports)]
use super::*;
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::stream;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;


#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VegaTaskRun {
    #[serde(default)]
    pub run_id: String,
    #[serde(default)]
    pub task_id: String,
    #[serde(default)]
    pub revision: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub recurring: bool,
    #[serde(default)]
    pub state: i32,
    #[serde(default)]
    pub state_label: String,
    #[serde(default)]
    pub activity_text: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub pending_input: Option<VegaPendingInput>,
    #[serde(default)]
    pub updated_unix: i64,
    #[serde(default)]
    pub steps: Vec<VegaTrajectoryStep>,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub can_retry: bool,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ListVegaTasksResponse {
    #[serde(default)]
    pub tasks: Vec<VegaTask>,
    #[serde(default)]
    pub next_page_token: String,
    #[serde(default)]
    pub total_size: i32,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ListVegaTaskRunsResponse {
    #[serde(default)]
    pub runs: Vec<VegaTaskRun>,
    #[serde(default)]
    pub next_page_token: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Serialize)]
pub struct VegaTaskActionRequest {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub task_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub run_id: String,
    #[serde(skip_serializing_if = "is_zero_i64")]
    pub expected_revision: i64,
    pub action: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub steer_message: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub input_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub selected_option_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub free_text: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub confirmed: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pending_hash: String,
}
pub(super) fn is_zero_i64(v: &i64) -> bool {
    *v == 0
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VegaTaskActionResponse {
    #[serde(default)]
    pub client_action_id: String,
    #[serde(default)]
    pub code: i32,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub task: Option<VegaTask>,
    #[serde(default)]
    pub run: Option<VegaTaskRun>,
}
/// Fetches the Gemini 1.156 continuous agent conversation (Monothread).
pub async fn get_agent_monothread(
    conversation_id: String,
    page_size: i32,
    page_token: String,
) -> Result<MonothreadConversation, String> {
    let mut parts = vec![format!("page_size={}", page_size.clamp(1, 100))];
    if !conversation_id.is_empty() {
        parts.push(format!(
            "conversation_id={}",
            url_encode_query(&conversation_id)
        ));
    }
    if !page_token.is_empty() {
        parts.push(format!("page_token={}", url_encode_query(&page_token)));
    }
    let path = format!("/v1/agent/monothread?{}", parts.join("&"));
    request_json("GET", &path, None).await
}
/// Lists Gemini 1.156 agent task runs (VegaTaskRun).
pub async fn list_agent_runs(refresh: bool) -> Result<Vec<VegaTaskRun>, String> {
    let path = if refresh {
        "/v1/agent/runs?refresh=1"
    } else {
        "/v1/agent/runs"
    };
    let resp: ListVegaTaskRunsResponse = request_json("GET", path, None).await?;
    Ok(resp.runs)
}
/// Applies a control action (pause/resume/run_now/delete/stop_run, etc.) to a Gemini 1.156 agent task or run.
pub async fn apply_agent_task_action(
    req: VegaTaskActionRequest,
) -> Result<VegaTaskActionResponse, String> {
    let body = serde_json::to_vec(&req).map_err(|e| e.to_string())?;
    request_json("POST", "/v1/agent/task-action", Some(&body)).await
}
/// Cursor-based byte buffer that extracts UTF-8 lines delimited by `\n` without repeated `memmove` from per-line `drain`.
#[derive(Default)]
pub(super) struct LineBuffer {
    pub(super) buf: Vec<u8>,
    pub(super) offset: usize,
}
impl LineBuffer {
    pub(super) fn extend_from_slice(&mut self, data: &[u8]) {
        if self.offset > 0 && self.offset == self.buf.len() {
            self.buf.clear();
            self.offset = 0;
        } else if self.offset >= 4096 && self.offset * 2 >= self.buf.len() {
            self.buf.drain(..self.offset);
            self.offset = 0;
        }
        self.buf.extend_from_slice(data);
    }

    pub(super) fn take_next_utf8_line(&mut self) -> Option<String> {
        let slice = &self.buf[self.offset..];
        let rel_nl = slice.iter().position(|&b| b == b'\n')?;
        let mut line_bytes = &slice[..rel_nl];
        if line_bytes.last() == Some(&b'\r') {
            line_bytes = &line_bytes[..line_bytes.len() - 1];
        }
        let s = String::from_utf8_lossy(line_bytes).into_owned();
        self.offset += rel_nl + 1;
        if self.offset == self.buf.len() {
            self.buf.clear();
            self.offset = 0;
        }
        Some(s)
    }

    pub(super) fn take_remaining_utf8_line(&mut self) -> Option<String> {
        if self.offset >= self.buf.len() {
            return None;
        }
        let mut line_bytes = &self.buf[self.offset..];
        if line_bytes.last() == Some(&b'\r') {
            line_bytes = &line_bytes[..line_bytes.len() - 1];
        }
        let s = String::from_utf8_lossy(line_bytes).into_owned();
        self.buf.clear();
        self.offset = 0;
        Some(s)
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SseFrame {
    pub(super) event: String,
    pub(super) data: String,
}
/// Reads chunked or plain HTTP bodies with shared size/CRLF guards and `LineBuffer`, yielding SSE events.
pub(super) struct SseStreamReader<R> {
    pub(super) reader: R,
    pub(super) chunked: bool,
    pub(super) max_chunk_bytes: usize,
    pub(super) pending: LineBuffer,
    pub(super) cur_event: String,
    pub(super) cur_data: String,
    pub(super) eof: bool,
}
impl<R: AsyncBufRead + Unpin> SseStreamReader<R> {
    pub(super) fn new(reader: R, chunked: bool) -> Self {
        Self::with_max_chunk_bytes(reader, chunked, MAX_HTTP_BODY_BYTES)
    }

    pub(super) fn with_max_chunk_bytes(reader: R, chunked: bool, max_chunk_bytes: usize) -> Self {
        Self {
            reader,
            chunked,
            max_chunk_bytes,
            pending: LineBuffer::default(),
            cur_event: String::new(),
            cur_data: String::new(),
            eof: false,
        }
    }

    pub(super) async fn read_next_piece(&mut self) -> Result<Option<Vec<u8>>, String> {
        if self.chunked {
            let mut size_line = String::new();
            let n = self
                .reader
                .read_line(&mut size_line)
                .await
                .map_err(|e| format!("Stream read error: {e}"))?;
            if n == 0 {
                return Ok(None);
            }
            let hex = size_line.trim().split(';').next().unwrap_or("0");
            let sz = usize::from_str_radix(hex, 16)
                .map_err(|e| format!("Failed to parse SSE chunk size ({hex}): {e}"))?;
            if sz == 0 {
                return Ok(None);
            }
            if sz > self.max_chunk_bytes {
                return Err(format!(
                    "SSE chunk size exceeded the maximum allowed limit ({}B)",
                    self.max_chunk_bytes
                ));
            }
            let mut buf = vec![0u8; sz];
            self.reader
                .read_exact(&mut buf)
                .await
                .map_err(|e| format!("Failed to read SSE chunk: {e}"))?;
            let mut crlf = [0u8; 2];
            self.reader
                .read_exact(&mut crlf)
                .await
                .map_err(|e| format!("Failed to read SSE chunk terminating CRLF: {e}"))?;
            if crlf != *b"\r\n" {
                return Err("SSE chunk terminator is not CRLF".into());
            }
            Ok(Some(buf))
        } else {
            let mut line = Vec::new();
            let max_bytes = self.max_chunk_bytes.saturating_add(1);
            let n = AsyncReadExt::take(&mut self.reader, max_bytes as u64)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|e| format!("Stream read error: {e}"))?;
            if n == 0 {
                return Ok(None);
            }
            if line.len() > self.max_chunk_bytes {
                return Err(format!(
                    "SSE line size exceeded the maximum allowed limit ({}B)",
                    self.max_chunk_bytes
                ));
            }
            Ok(Some(line))
        }
    }

    pub(super) fn apply_sse_line(&mut self, line: &str) {
        if let Some(rest) = line.strip_prefix("event:") {
            self.cur_event = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("data:") {
            if !self.cur_data.is_empty() {
                self.cur_data.push('\n');
            }
            self.cur_data.push_str(rest.trim());
        }
    }

    pub(super) async fn next_event(&mut self) -> Result<Option<SseFrame>, String> {
        loop {
            while let Some(line) = self.pending.take_next_utf8_line() {
                if line.is_empty() {
                    if !self.cur_data.is_empty() {
                        return Ok(Some(SseFrame {
                            event: std::mem::take(&mut self.cur_event),
                            data: std::mem::take(&mut self.cur_data),
                        }));
                    }
                    self.cur_event.clear();
                } else {
                    self.apply_sse_line(&line);
                }
            }

            if self.eof {
                // Flush any trailing line without a newline and pending events right before EOF.
                if let Some(last_line) = self.pending.take_remaining_utf8_line() {
                    self.apply_sse_line(&last_line);
                }
                if !self.cur_data.is_empty() {
                    return Ok(Some(SseFrame {
                        event: std::mem::take(&mut self.cur_event),
                        data: std::mem::take(&mut self.cur_data),
                    }));
                }
                return Ok(None);
            }

            match self.read_next_piece().await? {
                Some(piece) => self.pending.extend_from_slice(&piece),
                None => self.eof = true,
            }
        }
    }
}
pub(super) async fn dispatch_chat_sse_event(
    ev: &str,
    data: &str,
    tx: &mut iced::futures::channel::mpsc::Sender<StreamEvent>,
    sent_terminal: &mut bool,
) -> bool {
    if ev == "error" {
        let msg = serde_json::from_str::<serde_json::Value>(data)
            .ok()
            .and_then(|v| v.get("error")?.as_str().map(String::from))
            .unwrap_or_else(|| data.to_string());
        *sent_terminal = true;
        return tx.send(StreamEvent::Error(msg)).await.is_ok();
    }
    match serde_json::from_str::<ChatStreamChunk>(data) {
        Ok(chunk) => {
            let item = if ev == "done" {
                *sent_terminal = true;
                StreamEvent::Done(Box::new(chunk))
            } else {
                StreamEvent::Chunk(Box::new(chunk))
            };
            if tx.send(item).await.is_err() {
                return false;
            }
        }
        Err(e) => {
            if ev == "done" {
                *sent_terminal = true;
                return tx
                    .send(StreamEvent::Error(format!(
                        "Failed to parse stream completion (done) JSON: {e}"
                    )))
                    .await
                    .is_ok();
            }
        }
    }
    true
}
/// Streams SSE events in real time from a chunked or plain HTTP body.
pub fn stream_chat(req: ChatStreamRequest) -> impl Stream<Item = StreamEvent> {
    stream::channel(64, move |mut tx: iced::futures::channel::mpsc::Sender<StreamEvent>| async move {
        let body = match serde_json::to_vec(&req) {
            Ok(b) => b,
            Err(e) => {
                let _ = tx.send(StreamEvent::Error(e.to_string())).await;
                return;
            }
        };

        let (status, chunked, content_len, mut reader) =
            match send_http_request("POST", "/v1/chat/stream", Some(&body)).await {
                Ok(v) => v,
                Err(e) => {
                    let _ = tx.send(StreamEvent::Error(e)).await;
                    return;
                }
            };

        if status >= 400 {
            let rest = read_body_bytes(chunked, content_len, &mut reader)
                .await
                .unwrap_or_default();
            let _ = tx
                .send(StreamEvent::Error(format_http_error(status, &rest)))
                .await;
            return;
        }

        let mut sse = SseStreamReader::new(reader, chunked);
        let mut sent_terminal = false;

        loop {
            match sse.next_event().await {
                Ok(Some(frame)) => {
                    if !dispatch_chat_sse_event(
                        &frame.event,
                        &frame.data,
                        &mut tx,
                        &mut sent_terminal,
                    )
                    .await
                    {
                        return;
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    sent_terminal = true;
                    let _ = tx.send(StreamEvent::Error(e)).await;
                    break;
                }
            }
        }

        if !sent_terminal {
            let _ = tx
                .send(StreamEvent::Error(
                    "Stream ended without a completion signal".into(),
                ))
                .await;
        }
    })
    .boxed()
}
pub(super) fn stream_remote_events_for_profile_ref(
    profile: &Option<String>,
) -> impl Stream<Item = RemoteEvent> + use<> {
    stream_remote_events_for_profile(profile.clone())
}
