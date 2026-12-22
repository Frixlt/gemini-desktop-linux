#![allow(unused_imports)]
use super::*;

    use super::*;
    pub(super) fn make_test_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gemini-ui-capture-test-{tag}-{}-{}",
            std::process::id(),
            MEDIA_FILE_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create test root directory");
        dir
    }
    #[test]
    pub(super) fn temp_media_dir_precedence() {
        let tmp = Path::new("/tmp");
        assert_eq!(
            resolve_media_temp_dir_from(
                Some("/run/user/1000"),
                Some("/home/u/.cache"),
                Some("/home/u"),
                tmp,
                1000
            ),
            PathBuf::from("/run/user/1000/gemini-ui-media")
        );
        assert_eq!(
            resolve_media_temp_dir_from(
                Some(""),
                Some("/home/u/custom-cache"),
                Some("/home/u"),
                tmp,
                1000
            ),
            PathBuf::from("/home/u/custom-cache/gemini-ui-media")
        );
        assert_eq!(
            resolve_media_temp_dir_from(None, None, Some("/home/u"), tmp, 1000),
            PathBuf::from("/home/u/.cache/gemini-ui-media")
        );
        assert_eq!(
            resolve_media_temp_dir_from(None, None, None, tmp, 1000),
            PathBuf::from("/tmp/gemini-ui-1000/gemini-ui-media")
        );
    }
    #[test]
    pub(super) fn dedicated_dir_0700_file_0600_and_safe_cleanup_check() {
        let root = make_test_root("perms");
        let media_dir = ensure_media_temp_dir_at(&root.join(MEDIA_DIR_NAME))
            .expect("create dedicated media directory");
        let managed = create_private_media_file(&media_dir, SCREEN_FILE_PREFIX, "png")
            .expect("create temp capture file");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = fs::metadata(&media_dir).unwrap().permissions().mode() & 0o777;
            let file_mode = fs::metadata(&managed).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
            assert_eq!(file_mode, 0o600);
        }

        // External user files, unmanaged files inside the media dir, and symlinks must never be deleted.
        let user_file = root.join("gemini-screen-user.png");
        fs::write(&user_file, b"keep").unwrap();
        let unrelated_in_media = media_dir.join("notes.txt");
        fs::write(&unrelated_in_media, b"keep").unwrap();
        let traversal = media_dir.join("..").join("gemini-screen-user.png");

        #[cfg(unix)]
        let symlink_in_media = {
            let link = media_dir.join("gemini-screen-link.png");
            std::os::unix::fs::symlink(&user_file, &link).unwrap();
            link
        };

        assert!(is_managed_media_file_in(&managed, &media_dir));
        assert!(!is_managed_media_file_in(&user_file, &media_dir));
        assert!(!is_managed_media_file_in(&unrelated_in_media, &media_dir));
        assert!(!is_managed_media_file_in(&traversal, &media_dir));
        #[cfg(unix)]
        assert!(!is_managed_media_file_in(&symlink_in_media, &media_dir));

        assert!(!remove_managed_media_file_in(&user_file, &media_dir));
        assert!(!remove_managed_media_file_in(&unrelated_in_media, &media_dir));
        assert!(!remove_managed_media_file_in(&traversal, &media_dir));
        #[cfg(unix)]
        assert!(!remove_managed_media_file_in(&symlink_in_media, &media_dir));
        assert!(user_file.exists());
        assert!(unrelated_in_media.exists());

        assert!(remove_managed_media_file_in(&managed, &media_dir));
        assert!(!managed.exists());

        let _ = fs::remove_dir_all(&root);
    }
    #[test]
    pub(super) fn cleanup_stale_temp_media_and_voice_recorder_drop() {
        let root = make_test_root("cleanup");
        let media_dir = ensure_media_temp_dir_at(&root.join(MEDIA_DIR_NAME))
            .expect("create dedicated media directory");
        let f1 = create_private_media_file(&media_dir, SCREEN_FILE_PREFIX, "png").unwrap();
        let f2 = create_private_media_file(&media_dir, VOICE_FILE_PREFIX, "wav").unwrap();
        let non_managed = media_dir.join("other.dat");
        fs::write(&non_managed, b"keep").unwrap();

        // With a 24-hour threshold, newly created files must be preserved.
        assert_eq!(cleanup_stale_media_files_in(&media_dir, STALE_MEDIA_MAX_AGE), 0);
        assert!(f1.exists() && f2.exists());

        // With a 0-second threshold, only managed files are removed while unmanaged files stay.
        assert_eq!(cleanup_stale_media_files_in(&media_dir, Duration::ZERO), 2);
        assert!(!f1.exists() && !f2.exists());
        assert!(non_managed.exists());

        // Dropping VoiceRecorder without stop() must clean up the unused temp WAV file.
        let orphan_wav = create_private_media_file(&media_dir, VOICE_FILE_PREFIX, "wav").unwrap();
        assert!(orphan_wav.exists());
        if let Ok(child) = Command::new("sleep")
            .arg("5")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            let rec = VoiceRecorder {
                child,
                path: orphan_wav.clone(),
                keep_file: false,
            };
            drop(rec);
            assert!(!orphan_wav.exists());
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    pub(super) fn voice_recorder_stop_handles_already_exited_process() {
        let root = make_test_root("stopped-child");
        let media_dir = ensure_media_temp_dir_at(&root.join(MEDIA_DIR_NAME))
            .expect("create dedicated media directory");
        let wav_path = create_private_media_file(&media_dir, VOICE_FILE_PREFIX, "wav").unwrap();
        // Pre-write dummy data larger than the 44-byte WAV header
        fs::write(&wav_path, vec![0u8; 64]).unwrap();

        if let Ok(mut child) = Command::new("true")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            // Wait for the process to exit (before reaping)
            for _ in 0..20 {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let rec = VoiceRecorder {
                child,
                path: wav_path.clone(),
                keep_file: false,
            };
            let out = rec.stop().expect("should return cleanly even if process already exited");
            assert_eq!(out, wav_path);
            assert!(wav_path.exists());
        }

        let _ = fs::remove_dir_all(&root);
    }
    #[test]
    pub(super) fn clipboard_image_mime_priority_selection() {
        assert_eq!(
            select_clipboard_image_mime("text/plain\nimage/bmp\nimage/png\n"),
            Some(("image/png", "png"))
        );
        assert_eq!(
            select_clipboard_image_mime("TIMESTAMP\nTARGETS\nimage/jpeg;charset=binary\n"),
            Some(("image/jpeg", "jpg"))
        );
        assert_eq!(
            select_clipboard_image_mime("image/webp\n"),
            Some(("image/webp", "webp"))
        );
        assert_eq!(
            select_clipboard_image_mime("text/plain;charset=utf-8\nUTF8_STRING\n"),
            None
        );
    }
    #[test]
    pub(super) fn clipboard_image_save_and_managed_cleanup() {
        let root = make_test_root("clipboard-img");
        let media_dir = ensure_media_temp_dir_at(&root.join(MEDIA_DIR_NAME))
            .expect("create dedicated media directory");
        let png_bytes = b"\x89PNG\r\n\x1a\nfake-png-body";
        let saved = write_clipboard_image_bytes(&media_dir, "png", png_bytes)
            .expect("save clipboard image");

        assert!(saved.exists());
        assert_eq!(fs::read(&saved).unwrap(), png_bytes);
        assert!(is_managed_media_file_in(&saved, &media_dir));
        assert!(remove_managed_media_file_in(&saved, &media_dir));
        assert!(!saved.exists());

        assert!(write_clipboard_image_bytes(&media_dir, "png", b"").is_err());
        let _ = fs::remove_dir_all(&root);
    }
    #[test]
    pub(super) fn clipboard_file_uri_list_parsing_and_utf8_decoding() {
        let root = make_test_root("clipboard-uri");
        let space_file = root.join("my photo 1.png");
        let cyr_file = root.join("скриншот.png");
        fs::write(&space_file, b"png").unwrap();
        fs::write(&cyr_file, b"png").unwrap();

        let encoded_space = space_file.display().to_string().replace(' ', "%20");
        let encoded_cyr = cyr_file
            .display()
            .to_string()
            .replace("скриншот", "%D1%81%D0%BA%D1%80%D0%B8%D0%BD%D1%88%D0%BE%D1%82");
        let payload = format!(
            "copy\n# comment\nfile://{encoded_space}\nfile://localhost{encoded_cyr}\nfile:///nonexistent/missing.png\n"
        );

        let parsed = parse_clipboard_file_uris(&payload);
        assert_eq!(parsed, vec![space_file, cyr_file]);
        let _ = fs::remove_dir_all(&root);
    }
