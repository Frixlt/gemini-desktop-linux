#![allow(unused_imports)]
use super::*;

#[test]
fn 검색_및_대화목록_및_피드백_비동기_시퀀스_경합_차단() {
    use super::{ConversationSummary, ListConversationsResponse, SearchHit, SearchResponse};

    let (mut app, _) = App::new(true);

    // 1) ServerSearchLoaded: 검색어 변경/삭제 후 도착한 구 검색 결과 폐기
    let _ = app.update(Message::SearchQueryChanged("첫검색".into()));
    let _ = app.update(Message::SubmitServerSearch);
    let old_search_seq = app.search_seq;
    assert!(app.search_loading);

    let _ = app.update(Message::SearchQueryChanged(String::new()));
    assert!(!app.search_loading);
    let _ = app.update(Message::ServerSearchLoaded(
        old_search_seq,
        Ok(SearchResponse {
            hits: vec![SearchHit {
                conversation_id: "c_old".into(),
                title: "구 결과".into(),
                snippet: String::new(),
                request_id: String::new(),
            }],
        }),
    ));
    assert!(app.search_hits.is_empty());

    let _ = app.update(Message::SearchQueryChanged("새검색".into()));
    let _ = app.update(Message::SubmitServerSearch);
    let cur_search_seq = app.search_seq;
    let _ = app.update(Message::ServerSearchLoaded(
        old_search_seq,
        Err("구 오류".into()),
    ));
    assert!(app.search_loading);
    assert!(app.error_banner.is_none());
    let _ = app.update(Message::ServerSearchLoaded(
        cur_search_seq,
        Ok(SearchResponse {
            hits: vec![SearchHit {
                conversation_id: "c_new".into(),
                title: "새 결과".into(),
                snippet: String::new(),
                request_id: String::new(),
            }],
        }),
    ));
    assert!(!app.search_loading);
    assert_eq!(app.search_hits.len(), 1);
    assert_eq!(app.search_hits[0].conversation_id, "c_new");

    // 2) MoreConversationsLoaded: RefreshAll/ConversationsLoaded 이후 구 페이지 토큰 덮어쓰기 차단
    let make_conv = |id: &str| ConversationSummary {
        conversation_id: id.into(),
        title: id.into(),
        timestamp_unix: 100,
        ..Default::default()
    };
    let _ = app.update(Message::ConversationsLoaded(Ok(ListConversationsResponse {
        conversations: vec![make_conv("c1")],
        next_page_token: "tok_page_2".into(),
    })));
    let stale_list_seq = app.conv_list_seq;
    let _ = app.update(Message::LoadMoreConversations);
    assert!(app.loading_more_conversations);

    // RefreshAll 또는 새 ConversationsLoaded가 끼어들면 구 페이지 응답은 무시된다.
    let _ = app.update(Message::RefreshAll);
    let _ = app.update(Message::ConversationsLoaded(Ok(ListConversationsResponse {
        conversations: vec![make_conv("c_fresh")],
        next_page_token: "tok_fresh_2".into(),
    })));
    let _ = app.update(Message::MoreConversationsLoaded(
        stale_list_seq,
        Ok(ListConversationsResponse {
            conversations: vec![make_conv("c_stale_page2")],
            next_page_token: "tok_stale_3".into(),
        }),
    ));
    assert_eq!(app.conversations.len(), 1);
    assert_eq!(app.conversations[0].conversation_id, "c_fresh");
    assert_eq!(
        app.conversations_next_page_token.as_deref(),
        Some("tok_fresh_2")
    );

    // 현재 세대와 일치하는 MoreConversationsLoaded만 정상 반영된다.
    let valid_list_seq = app.conv_list_seq;
    let _ = app.update(Message::MoreConversationsLoaded(
        valid_list_seq,
        Ok(ListConversationsResponse {
            conversations: vec![make_conv("c_fresh_page2")],
            next_page_token: "tok_fresh_3".into(),
        }),
    ));
    assert_eq!(app.conversations.len(), 2);
    assert_eq!(
        app.conversations_next_page_token.as_deref(),
        Some("tok_fresh_3")
    );

    // 3) FeedbackSent: 대화 전환 후 도착한 실패 롤백이 새 대화 피드백을 오염시키지 않음
    app.messages
        .push(ChatMessage::model("응답 A".into(), String::new(), String::new()));
    let old_conv_seq = app.conv_load_seq;
    let _ = app.update(Message::SendFeedback(0, true));
    assert_eq!(app.message_feedback.get(&0), Some(&true));

    // 새 대화로 전환 후 새 대화의 0번 메시지에 false 피드백 부여
    let _ = app.update(Message::NewChat);
    app.messages
        .push(ChatMessage::model("응답 B".into(), String::new(), String::new()));
    app.message_feedback.insert(0, false);

    // 이전 대화의 피드백 실패가 뒤늦게 도착해도 새 대화 피드백(false)과 error_banner를 건드리지 않는다.
    let _ = app.update(Message::FeedbackSent(
        old_conv_seq,
        0,
        None,
        Err("stale network error".into()),
    ));
    assert_eq!(app.message_feedback.get(&0), Some(&false));
    assert!(app.error_banner.is_none());

    // 현재 대화 세대의 실패는 정상 롤백된다.
    let cur_conv_seq = app.conv_load_seq;
    let _ = app.update(Message::FeedbackSent(
        cur_conv_seq,
        0,
        Some(true),
        Err("current error".into()),
    ));
    assert_eq!(app.message_feedback.get(&0), Some(&true));
    assert!(app.error_banner.is_some());
}

#[test]
fn 트레이_미지원_폴백_및_활성대화삭제_토스트_및_재생성_첨부_유지() {
    use super::{resolve_canvas_temp_dir_from, tray, write_canvas_html_file};
    use std::path::{Path, PathBuf};

    // 1) --tray 모드(창 없음)에서 트레이 미지원 시 메인 창을 자동 오픈한다.
    let (mut app, _) = App::new(true);
    assert!(app.main_window.is_none());
    let _ = app.update(Message::TrayEventReceived(tray::TrayEvent::Ready {
        available: false,
        updater: None,
    }));
    assert!(app.main_window.is_some());

    // 2) 활성 대화 삭제 시 NewChat 이후에도 삭제 토스트가 유지된다.
    app.active_conv_id = Some("conv_active".into());
    let _ = app.update(Message::ConversationDeleted(Ok("conv_active".into())));
    assert!(app.active_conv_id.is_none());
    assert!(
        app.toast
            .as_ref()
            .is_some_and(|(msg, _)| msg.contains("삭제") || msg.contains("deleted") || msg.contains("удалён")),
        "toast={:?}",
        app.toast
    );

    // 3) RegenerateLast 시 실제 존재하는 첨부 파일 경로는 유지하고 삭제된 파일은 안전 제외한다.
    let existing = std::env::temp_dir().join(format!(
        "gemini-regen-keep-{}.txt",
        std::process::id()
    ));
    let missing = std::env::temp_dir().join(format!(
        "gemini-regen-missing-{}.txt",
        std::process::id()
    ));
    std::fs::write(&existing, b"hello").unwrap();
    let _ = std::fs::remove_file(&missing);

    let _ = app.dispatch_prompt(
        "첨부 확인".into(),
        vec![existing.clone(), missing.clone()],
    );
    let seq = app.stream_seq;
    let _ = app.update(Message::StreamReceived(
        seq,
        StreamEvent::Done(Box::new(dummy_chunk("", "첫 답변"))),
    ));
    assert!(!app.is_streaming);

    let _ = app.update(Message::RegenerateLast);
    assert!(app.is_streaming);
    let user_msg = app
        .messages
        .iter()
        .rev()
        .find(|m| m.role == super::Role::User)
        .expect("재전송 사용자 메시지 존재");
    assert_eq!(user_msg.attachment_paths, vec![existing.clone()]);
    assert_eq!(user_msg.attachments.len(), 1);
    app.cancel_active_stream();
    let _ = std::fs::remove_file(&existing);

    // 4) Canvas HTML /tmp 폴백 경로 UID 분리 및 0600 파일 권한 확인
    assert_eq!(
        resolve_canvas_temp_dir_from(None, None, Path::new("/tmp"), 1000),
        PathBuf::from("/tmp/gemini-ui-1000/gemini-ui-canvas")
    );
    let test_dir = std::env::temp_dir()
        .join(format!("gemini-ui-canvas-test-{}", std::process::id()))
        .join("gemini-ui-canvas");
    let _ = std::fs::remove_dir_all(test_dir.parent().unwrap());
    let html_path = write_canvas_html_file(&test_dir, "demo", "<html></html>")
        .expect("Canvas HTML 저장 성공");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file_mode = std::fs::metadata(&html_path).unwrap().permissions().mode() & 0o777;
        let dir_mode = std::fs::metadata(&test_dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(file_mode, 0o600);
        assert_eq!(dir_mode, 0o700);
    }
    let _ = std::fs::remove_dir_all(test_dir.parent().unwrap());
}

#[test]
fn 이미지_캐시_바이트_상한_활성대화키_우선보존_및_실패키_상한() {
    use super::{GeneratedImage, MAX_FAILED_IMAGE_KEYS, image, markdown_view};

    let (mut app, _) = App::new(true);

    // 활성 대화에 포함된 생성 이미지 키 등록
    let active_url = "https://example.com/active.png";
    let active_key = markdown_view::generated_image_cache_key(active_url);
    let mut msg = ChatMessage::model("이미지".into(), String::new(), String::new());
    msg.generated_images.push(GeneratedImage {
        placeholder_id: "img_active".into(),
        url: active_url.into(),
        title: "active".into(),
    });
    app.messages.push(msg);

    // 한도: 최대 10개, 최대 100바이트
    app.cache_library_image_with_limits(
        active_key.clone(),
        40,
        image::Handle::from_bytes(vec![1u8; 40]),
        10,
        100,
    );
    app.cache_library_image_with_limits(
        "lib_old_1".into(),
        40,
        image::Handle::from_bytes(vec![2u8; 40]),
        10,
        100,
    );
    // 3번째(40B) 추가 시 총 120B > 100B -> 활성 대화 키(active_key) 대신 비활성 키(lib_old_1)가 먼저 퇴거되어야 한다.
    app.cache_library_image_with_limits(
        "lib_new_2".into(),
        40,
        image::Handle::from_bytes(vec![3u8; 40]),
        10,
        100,
    );
    assert!(app.library_image_cache.contains_key(&active_key));
    assert!(!app.library_image_cache.contains_key("lib_old_1"));
    assert!(app.library_image_cache.contains_key("lib_new_2"));
    assert_eq!(app.library_image_bytes, 80);

    // failed_image_keys 상한(256) 및 RetryLibraryImage 실패 목록 제거 + 재요청(inflight 등록) 검증
    for i in 0..(MAX_FAILED_IMAGE_KEYS + 20) {
        app.record_failed_image_key(format!("fail_{i}"));
    }
    assert_eq!(app.failed_image_keys.len(), MAX_FAILED_IMAGE_KEYS);
    assert!(!app.failed_image_keys.contains("fail_0"));
    assert!(app.failed_image_keys.contains(&format!("fail_{}", MAX_FAILED_IMAGE_KEYS + 19)));

    // active_key가 캐시에서 비워지고 실패 상태일 때 RetryLibraryImage가 실패 목록 제거 + inflight 등록
    app.library_image_cache.remove(&active_key);
    app.record_failed_image_key(active_key.clone());
    let _ = app.update(Message::RetryLibraryImage(active_key.clone()));
    assert!(!app.failed_image_keys.contains(&active_key));
    assert!(app.inflight_image_keys.contains(&active_key));
}

#[test]
fn 원격기기_캐시_동기화_및_참조_반환() {
    use super::{DevicesResponse, HealthResponse, RegisteredDevice, RemoteStatusSnapshot};

    let (mut app, _) = App::new(true);
    assert!(app.available_remote_devices().is_empty());

    // 1) DevicesLoaded 시 cached_remote_devices 동기화
    let _ = app.update(Message::DevicesLoaded(Ok(DevicesResponse {
        devices: vec![
            RegisteredDevice {
                device_id: "dev-remote".into(),
                device_name: "MacBook".into(),
                remote_enabled: true,
                tool_count: 5,
                folders: None,
            },
            RegisteredDevice {
                device_id: "dev-local".into(),
                device_name: "ArchPC".into(),
                remote_enabled: false,
                tool_count: 0,
                folders: None,
            },
        ],
    })));
    assert_eq!(app.available_remote_devices().len(), 0);
    assert!(app.selected_target_device().is_none());

    // 2) RemoteStatusLoaded 시 로컬 기기 상태 병합 및 캐시 갱신
    let _ = app.update(Message::RemoteStatusLoaded(Ok(RemoteStatusSnapshot {
        device_id: "dev-local".into(),
        device_name: "ArchPC".into(),
        remote_enabled: true,
        tool_count: 12,
        connected_folders: vec!["/home/sam/work".into()],
        ..RemoteStatusSnapshot::default()
    })));
    let local = app
        .available_remote_devices()
        .iter()
        .find(|d| d.device_id == "dev-local")
        .expect("로컬 기기 캐시 존재");
    assert!(local.remote_enabled);
    assert_eq!(local.tool_count, 12);
    assert_eq!(local.folders.as_deref(), Some(&["/home/sam/work".to_string()][..]));

    // 3) 새 기기 상태에서 HealthLoaded(Ok)로 로컬 기기 캐시 동기화
    let (mut app2, _) = App::new(true);
    let _ = app2.update(Message::HealthLoaded(Ok(HealthResponse {
        ok: true,
        device_name: "LinuxBox".into(),
        device_id: "dev-health".into(),
    })));
    assert_eq!(app2.available_remote_devices().len(), 1);
    assert_eq!(app2.available_remote_devices()[0].device_id, "dev-health");
}

#[test]
fn 멘션_삽입시_뒤쪽_기존_텍스트_보존() {
    use super::{replace_mention_token, text_editor};

    assert_eq!(
        replace_mention_token("안녕 @cod 요약해줘", "Coding", Some("cod")),
        "안녕 @Coding 요약해줘"
    );
    assert_eq!(
        replace_mention_token("앞문장 @gem\n다음줄 내용", "Gemini", Some("gem")),
        "앞문장 @Gemini\n다음줄 내용"
    );
    assert_eq!(
        replace_mention_token("안녕 @cod\n", "Coding", Some("cod")),
        "안녕 @Coding "
    );

    let (mut app, _) = App::new(true);
    app.composer = text_editor::Content::with_text("검토 부탁 @cod 나머지 문장");
    app.mention_query = Some("cod".into());
    let _ = app.update(Message::InsertMention("Coding".into()));
    assert_eq!(app.composer.text().trim_end_matches('\n'), "검토 부탁 @Coding 나머지 문장");
    assert!(app.mention_query.is_none());
}

