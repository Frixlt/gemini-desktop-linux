#![allow(unused_imports)]
use super::*;
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::stream;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;


pub(super) fn stream_remote_events_for_profile(profile: Option<String>) -> impl Stream<Item = RemoteEvent> {
    stream::channel(
        32,
        move |mut tx: iced::futures::channel::mpsc::Sender<RemoteEvent>| async move {
            let mut was_connected = false;
            loop {
                if let Ok((status, chunked, _content_len, reader)) =
                    send_http_request_for_profile(
                        profile.as_deref(),
                        "GET",
                        "/v1/remote/events",
                        None,
                    )
                    .await
                    && status < 400
                {
                    was_connected = true;
                    if tx.send(RemoteEvent::Connected).await.is_err() {
                        return;
                    }
                    let mut sse = SseStreamReader::new(reader, chunked);
                    while let Ok(Some(frame)) = sse.next_event().await {
                        if frame.event == "status" {
                            if let Ok(snap) =
                                serde_json::from_str::<RemoteStatusSnapshot>(&frame.data)
                                && tx.send(RemoteEvent::Status(snap)).await.is_err()
                            {
                                return;
                            }
                        } else if frame.event == "tool"
                            && let Ok(tool_ev) = serde_json::from_str::<ToolExecEvent>(&frame.data)
                            && tx.send(RemoteEvent::Tool(tool_ev)).await.is_err()
                        {
                            return;
                        }
                    }
                }
                if was_connected {
                    was_connected = false;
                    if tx.send(RemoteEvent::Disconnected).await.is_err() {
                        return;
                    }
                }
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        },
    )
    .boxed()
}
/// Subscribes to daemon remote control status and live tool execution SSE (`/v1/remote/events`)
/// keyed by `profile` so iced restarts the stream whenever the active profile changes.
#[allow(dead_code)]
pub fn stream_remote_events_subscription(
    profile: Option<String>,
) -> iced::Subscription<RemoteEvent> {
    iced::Subscription::run_with(profile, stream_remote_events_for_profile_ref)
}
