#![allow(unused_imports)]
use super::*;

    use super::*;

    #[test]
    fn queue_enqueue_edit_migrate_and_pop_fifo() {
        let mut q = QueuedMessagesState::default();
        let id1 = q.enqueue(
            NEW_CONV_QUEUE_KEY.into(),
            "first msg".into(),
            Some("quoted".into()),
            Vec::new(),
        );
        let id2 = q.enqueue(
            NEW_CONV_QUEUE_KEY.into(),
            "second msg".into(),
            None,
            Vec::new(),
        );
        q.start_edit(NEW_CONV_QUEUE_KEY, id2);
        q.migrate_key(NEW_CONV_QUEUE_KEY, "c_123");
        assert!(q.items(NEW_CONV_QUEUE_KEY).is_empty());
        assert_eq!(q.items("c_123").len(), 2);
        assert_eq!(q.editing.as_ref().map(|e| e.0.as_str()), Some("c_123"));

        if let Some((_, _, ref mut d)) = q.editing {
            *d = "edited second".into();
        }
        q.save_edit();
        assert_eq!(q.items("c_123")[1].raw_text, "edited second");

        let popped1 = q.pop_first("c_123").unwrap();
        assert_eq!(popped1.id, id1);
        let (payload, _) = QueuedMessagesState::format_payload(&popped1);
        assert_eq!(payload, "> quoted\n\nfirst msg");

        let popped2 = q.pop_first("c_123").unwrap();
        assert_eq!(popped2.raw_text, "edited second");
        assert!(q.items("c_123").is_empty());
    }
