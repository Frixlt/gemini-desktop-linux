#![allow(unused_imports)]
use super::*;

    use super::*;

    #[test]
    fn url_encode_query_handles_korean_and_spaces() {
        assert_eq!(url_encode_query("abc 123"), "abc%20123");
        assert_eq!(url_encode_query("café"), "caf%C3%A9");
    }

    #[test]
    fn reconstructs_multibyte_utf8_line_across_chunk_boundary() {
        let raw = "data: {\"text\":\"UTF-8 streaming\"}\r\n\r\n".as_bytes();
        // Splitting mid-character must still reconstruct cleanly across chunks.
        let split_at = 17;
        let mut pending = LineBuffer::default();
        pending.extend_from_slice(&raw[..split_at]);
        assert!(pending.take_next_utf8_line().is_none());

        pending.extend_from_slice(&raw[split_at..]);
        let line1 = pending.take_next_utf8_line().expect("first line should be extracted");
        assert_eq!(line1, "data: {\"text\":\"UTF-8 streaming\"}");
        let line2 = pending.take_next_utf8_line().expect("empty separator line should be extracted");
        assert_eq!(line2, "");
    }

    #[test]
    fn flushes_trailing_sse_line_without_newline_and_encodes_path() {
        let mut pending = LineBuffer::default();
        pending.extend_from_slice(b"data: {\"done\":true}");
        assert!(pending.take_next_utf8_line().is_none());
        assert_eq!(
            pending.take_remaining_utf8_line().as_deref(),
            Some("data: {\"done\":true}")
        );
        assert!(pending.take_remaining_utf8_line().is_none());
        assert_eq!(url_encode_query("c_1/2?x=1#a"), "c_1%2F2%3Fx%3D1%23a");
    }

    #[test]
    fn localapi_json_contract_and_forward_compatible_deserialization() {
        // 1) /health contract
        let health: HealthResponse = serde_json::from_str(
            r#"{"ok":true,"device_id":"TEST-DEVICE-0001","device_name":"test-ws","socket":"/tmp/a.sock","future_field":123}"#,
        )
        .expect("HealthResponse deserialization");
        assert!(health.ok);
        assert_eq!(health.device_name, "test-ws");

        // 2) /v1/preferences full field contract
        let prefs: UIPreferences = serde_json::from_str(
            r#"{
                "selected_model_id":"gemini-3-pro",
                "thinking_level":4,
                "theme_mode":"dark",
                "language":"ko",
                "personal_intelligence":true,
                "custom_instructions":"Keep it concise",
                "close_to_tray":false,
                "start_in_task_mode":true,
                "sidebar_width":320,
                "unknown_future_opt":{"nested":true}
            }"#,
        )
        .expect("full UIPreferences deserialization");
        assert_eq!(prefs.selected_model_id, "gemini-3-pro");
        assert_eq!(prefs.thinking_level, 4);
        assert!(!prefs.close_to_tray);
        assert!(prefs.start_in_task_mode);
        assert_eq!(prefs.sidebar_width, 320);

        // 3) Backward-compatible defaults for older daemons missing fields
        let minimal: UIPreferences =
            serde_json::from_str("{}").expect("empty UIPreferences deserialization");
        assert!(minimal.close_to_tray);
        assert!(!minimal.start_in_task_mode);
        assert_eq!(minimal.sidebar_width, 0);

        // 4) Gemini 1.153 new fields (model_display_name, memory_saved, segment_breaks, collapsed_browsers, imports)
        let turn: ConversationTurn = serde_json::from_str(
            r#"{
                "conversation_id":"c_1",
                "request_id":"r_1",
                "response_id":"rc_1",
                "model_attribution":"Gemini 3",
                "model_display_name":"Gemini 3 Pro",
                "memory_saved":true,
                "segment_breaks":[{"previous_segment_id":"s1","next_segment_id":"s2"}],
                "collapsed_browsers":[{"state":2,"conversation_id":"c_1","request_id":"r_1"}]
            }"#,
        )
        .expect("1.153 ConversationTurn deserialization");
        assert_eq!(turn.model_display_name, "Gemini 3 Pro");
        assert!(turn.memory_saved);
        assert_eq!(turn.segment_breaks.len(), 1);
        assert_eq!(turn.collapsed_browsers.len(), 1);

        let imports: ListImportsResponse = serde_json::from_str(
            r#"{"entries":[{"id":"imp_1","import_timestamp_unix":1733500000,"conversation_count":3,"status":2,"status_label":"completed"}]}"#,
        )
        .expect("ListImportsResponse deserialization");
        assert_eq!(imports.entries.len(), 1);
        assert_eq!(imports.entries[0].status_label, "completed");
    }

    #[test]
    fn sse_backpressure_prevents_drops_and_detects_closed_receiver() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("create test runtime");
        rt.block_on(async {
            let (mut tx, mut rx) = iced::futures::channel::mpsc::channel::<StreamEvent>(1);
            let producer = tokio::spawn(async move {
                let mut sent_terminal = false;
                assert!(
                    dispatch_chat_sse_event(
                        "chunk",
                        r#"{"delta":"first"}"#,
                        &mut tx,
                        &mut sent_terminal,
                    )
                    .await
                );
                assert!(!sent_terminal);
                assert!(
                    dispatch_chat_sse_event(
                        "chunk",
                        r#"{"delta":"second"}"#,
                        &mut tx,
                        &mut sent_terminal,
                    )
                    .await
                );
                assert!(
                    dispatch_chat_sse_event(
                        "done",
                        r#"{"text":"firstsecond","done":true}"#,
                        &mut tx,
                        &mut sent_terminal,
                    )
                    .await
                );
                assert!(sent_terminal);
            });

            let mut received = Vec::new();
            while let Some(ev) = rx.next().await {
                received.push(ev);
            }
            producer.await.expect("producer should finish cleanly");
            assert_eq!(received.len(), 3);
            assert!(matches!(&received[0], StreamEvent::Chunk(c) if c.delta == "first"));
            assert!(matches!(&received[1], StreamEvent::Chunk(c) if c.delta == "second"));
            assert!(matches!(&received[2], StreamEvent::Done(c) if c.text == "firstsecond"));

            // Return false to stop the stream once the receiver is dropped.
            let (mut tx2, rx2) = iced::futures::channel::mpsc::channel::<StreamEvent>(1);
            drop(rx2);
            let mut sent_terminal = false;
            assert!(
                !dispatch_chat_sse_event(
                    "error",
                    r#"{"error":"boom"}"#,
                    &mut tx2,
                    &mut sent_terminal,
                )
                .await
            );
            assert!(sent_terminal);
        });
    }

    #[test]
    fn shared_sse_reader_enforces_chunk_size_limit_and_crlf() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("create test runtime");
        rt.block_on(async {
            // 1) Decode multiple events from valid chunked SSE
            let ev1 = "event: status\ndata: {\"remote_enabled\":true}\n\n";
            let ev2 = "event: tool\ndata: {\"tool_name\":\"bash\"}\n\n";
            let chunked_raw = format!(
                "{:x}\r\n{}\r\n{:x}\r\n{}\r\n0\r\n\r\n",
                ev1.len(),
                ev1,
                ev2.len(),
                ev2
            );
            let mut reader = SseStreamReader::new(BufReader::new(chunked_raw.as_bytes()), true);
            assert_eq!(
                reader.next_event().await.unwrap(),
                Some(SseFrame {
                    event: "status".into(),
                    data: "{\"remote_enabled\":true}".into(),
                })
            );
            assert_eq!(
                reader.next_event().await.unwrap(),
                Some(SseFrame {
                    event: "tool".into(),
                    data: "{\"tool_name\":\"bash\"}".into(),
                })
            );
            assert_eq!(reader.next_event().await.unwrap(), None);

            // 2) Reject chunks exceeding MAX_HTTP_BODY_BYTES before allocation
            let oversized = format!("{:x}\r\n", MAX_HTTP_BODY_BYTES + 1);
            let mut over_reader = SseStreamReader::new(BufReader::new(oversized.as_bytes()), true);
            let err = over_reader
                .next_event()
                .await
                .expect_err("should error when chunk exceeds max size");
            assert!(err.contains("maximum allowed limit"), "err={err}");

            // 3) Detect missing or invalid chunk-terminating CRLF
            let truncated_crlf = b"4\r\ndata";
            let mut crlf_reader = SseStreamReader::new(BufReader::new(&truncated_crlf[..]), true);
            let crlf_err = crlf_reader
                .next_event()
                .await
                .expect_err("should error on missing CRLF");
            assert!(crlf_err.contains("CRLF"), "crlf_err={crlf_err}");

            let bad_crlf = b"4\r\ndataXX";
            let mut bad_crlf_reader = SseStreamReader::new(BufReader::new(&bad_crlf[..]), true);
            let bad_err = bad_crlf_reader
                .next_event()
                .await
                .expect_err("should error on invalid CRLF");
            assert!(bad_err.contains("CRLF"), "bad_err={bad_err}");

            // 4) Flush trailing plain SSE line without newline
            let plain_raw = b"event: done\ndata: {\"ok\":true}";
            let mut plain_reader = SseStreamReader::new(BufReader::new(&plain_raw[..]), false);
            assert_eq!(
                plain_reader.next_event().await.unwrap(),
                Some(SseFrame {
                    event: "done".into(),
                    data: "{\"ok\":true}".into(),
                })
            );
            assert_eq!(plain_reader.next_event().await.unwrap(), None);
        });
    }

    #[test]
    fn v150_dtos_deserialize_with_forward_compatibility() {
        let br: BranchConversationResponse = serde_json::from_str(
            r#"{"conversation":{"conversation_id":"c_br","title":"Branched","unknown_field":1}}"#,
        )
        .expect("parse BranchConversationResponse");
        assert_eq!(br.conversation.conversation_id, "c_br");
        assert_eq!(br.conversation.title, "Branched");

        let sk: ListSkillsResponse = serde_json::from_str(
            r#"{"skills":[{"skill_id":"s1","display_name":"Reviewer","enabled":true,"is_shared":true,"extra":42}]}"#,
        )
        .expect("parse ListSkillsResponse");
        assert_eq!(sk.skills.len(), 1);
        assert!(sk.skills[0].enabled);
        assert!(sk.skills[0].is_shared);

        let qt: GeminiQuotaResult = serde_json::from_str(
            r#"{"quotas":[{"unit":2,"percentage":0,"available_quota":11999,"max_quota":12000,"banner_text":"Normal"}],"best_bard_mode_for_next_turn":"neon"}"#,
        )
        .expect("parse GeminiQuotaResult");
        assert_eq!(qt.quotas.len(), 1);
        assert_eq!(qt.quotas[0].available_quota, 11999.0);
        assert_eq!(qt.best_bard_mode_for_next_turn, "neon");
    }

    #[test]
    fn sse_done_json_parse_failure_emits_explicit_error() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("create test runtime");
        rt.block_on(async {
            let (mut tx, mut rx) = iced::futures::channel::mpsc::channel::<StreamEvent>(4);
            let mut sent_terminal = false;
            assert!(
                dispatch_chat_sse_event("done", "{broken-json", &mut tx, &mut sent_terminal).await
            );
            assert!(sent_terminal);
            let ev = rx.next().await.expect("receive parse failure error event");
            assert!(
                matches!(ev, StreamEvent::Error(ref msg) if msg.contains("Failed to parse")),
                "Unexpected event: {ev:?}"
            );
        });
    }

    #[test]
    fn format_http_error_extracts_error_field_from_json() {
        assert_eq!(
            format_http_error(
                502,
                r#"{"error":"gRPC error (status=13, msg=Dependency RPC failed)"}"#.as_bytes(),
            ),
            "gRPC error (status=13, msg=Dependency RPC failed)"
        );
        assert_eq!(
            format_http_error(502, b"Bad Gateway"),
            "HTTP 502: Bad Gateway"
        );
        assert_eq!(format_http_error(503, b"   "), "HTTP 503");
    }

    #[test]
    fn v156_agent_dtos_deserialize_with_forward_compatibility() {
        let mono: MonothreadConversation = serde_json::from_str(
            r#"{"conversation_id":"c_mono_1","turns":[],"older_page_token":"tok1","topic_clusters":[{"cluster_id":"cl1","label":"Morning Brief","turn_count":2}],"unknown_v157":true}"#,
        )
        .expect("parse MonothreadConversation");
        assert_eq!(mono.conversation_id, "c_mono_1");
        assert_eq!(mono.older_page_token, "tok1");
        assert_eq!(mono.topic_clusters.len(), 1);
        assert_eq!(mono.topic_clusters[0].label, "Morning Brief");

        let runs: ListVegaTaskRunsResponse = serde_json::from_str(
            r#"{"runs":[{"run_id":"r1","task_id":"t1","title":"Digest","state":2,"state_label":"running","activity_text":"Searching","steps":[{"state":2,"state_label":"done","text":"Fetched"}]}]}"#,
        )
        .expect("parse ListVegaTaskRunsResponse");
        assert_eq!(runs.runs.len(), 1);
        assert_eq!(runs.runs[0].state_label, "running");
        assert_eq!(runs.runs[0].steps.len(), 1);

        let req = ChatStreamRequest {
            text: "hello".into(),
            quoted_text: String::new(),
            conversation_id: "c_mono_1".into(),
            parent_request_id: String::new(),
            parent_response_id: String::new(),
            temporary: false,
            bot_id: String::new(),
            project_id: String::new(),
            mode_category: 0,
            mode_variant_id: String::new(),
            skip_thinking: false,
            thinking_level: 0,
            feature_mode: 0,
            personal_intelligence: false,
            agent_task: true,
            agent_direct_message: true,
            target_device_id: String::new(),
            target_device_name: String::new(),
            file_paths: Vec::new(),
            fast_computer_use: false,
        };
        let encoded = serde_json::to_string(&req).expect("serialize ChatStreamRequest");
        assert!(encoded.contains("\"agent_direct_message\":true"));
    }

    #[test]
    fn tos_required_error_detection_and_response_parse() {
        assert!(is_tos_required_error(
            "gRPC error (status=9, msg=Before proceeding, please accept our terms of service.)"
        ));
        assert!(is_tos_required_error(
            "status=9 (FAILED_PRECONDITION), msg=Before proceeding, please accept our terms of service."
        ));
        assert!(!is_tos_required_error(
            "gRPC error (status=13, msg=Dependency RPC failed)"
        ));

        let parsed: TermsOfServiceResponse = serde_json::from_str(
            r#"{"tos_version":9,"tos_version_no":9,"tos_data":{"title":"Welcome to Gemini","title_paragraph":"Intro","sections":[{"heading":"Section 1","paragraphs":["P1","P2"]}],"short_form_tos_text":"Footer","robin_privacy_url":"https://support.google.com/gemini?p=privacy_notice"}}"#,
        )
        .expect("deserialize TermsOfServiceResponse");
        assert_eq!(parsed.tos_version, 9);
        assert_eq!(parsed.tos_version_no, 9);
        let td = parsed.tos_data.expect("tos_data");
        assert_eq!(td.title, "Welcome to Gemini");
        assert_eq!(td.sections.len(), 1);
        assert_eq!(td.sections[0].paragraphs.len(), 2);
    }

    #[test]
    fn browser_settings_dto_deserializes_with_defaults() {
        let parsed: BrowserSettingsResponse = serde_json::from_str(
            r#"{
                "preferred_browser": "zen",
                "permission": "ask",
                "detected_browsers": [
                    {"id": "zen", "name": "Zen Browser", "binary": "/usr/bin/zen", "installed": true},
                    {"id": "chrome", "name": "Google Chrome", "installed": false}
                ],
                "future_field": 42
            }"#,
        )
        .expect("deserialize BrowserSettingsResponse");
        assert_eq!(parsed.preferred_browser, "zen");
        assert_eq!(parsed.permission, "ask");
        assert_eq!(parsed.detected_browsers.len(), 2);
        assert!(parsed.detected_browsers[0].installed);
        assert_eq!(parsed.detected_browsers[1].binary, "");
        assert!(!parsed.detected_browsers[1].installed);

        let empty: BrowserSettingsResponse =
            serde_json::from_str("{}").expect("empty BrowserSettingsResponse");
        assert_eq!(empty.preferred_browser, "");
        assert_eq!(empty.permission, "");
        assert!(empty.detected_browsers.is_empty());
    }
