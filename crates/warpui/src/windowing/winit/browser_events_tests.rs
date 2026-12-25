use super::*;

#[test]
fn obsolete_completion_cannot_finish_a_newer_navigation() {
    let mut state = BrowserNavigationState {
        navigation: Some(BrowserNavigationStatus::Starting { id: 7 }),
        ..Default::default()
    };
    assert!(!state.complete(6, false, 3));
    assert_eq!(
        state.navigation,
        Some(BrowserNavigationStatus::Starting { id: 7 })
    );
    assert!(state.complete(7, true, 0));
    assert!(!state.complete(6, false, 3));
    assert_eq!(
        state.navigation,
        Some(BrowserNavigationStatus::Completed {
            id: 7,
            success: true,
            web_error: 0
        })
    );
}

#[test]
fn observer_attached_during_navigation_can_receive_its_failure() {
    let mut state = BrowserNavigationState::default();
    assert!(state.complete(12, false, 7));
    assert_eq!(
        state.navigation,
        Some(BrowserNavigationStatus::Completed {
            id: 12,
            success: false,
            web_error: 7
        })
    );
}

#[test]
fn requested_navigation_does_not_treat_old_title_or_loading_as_a_new_document() {
    let (wake, _receiver) = mpsc::channel(1);
    let mut mailbox = Mailbox {
        state: BrowserNavigationState::default(),
        latest: Ok(BrowserNavigationState::default()),
        wake,
        awaiting_source: true,
        new_windows: VecDeque::new(),
    };
    mailbox.note_document_event(DocumentEvent::Title);
    mailbox.note_document_event(DocumentEvent::Other);
    assert_eq!(mailbox.state.document_revision, 0);
    assert_eq!(mailbox.state.source_revision, 0);
    mailbox.note_document_event(DocumentEvent::Source);
    assert_eq!(mailbox.state.document_revision, 1);
    assert_eq!(mailbox.state.source_revision, 1);
    mailbox.note_document_event(DocumentEvent::Other);
    assert_eq!(mailbox.state.document_revision, 1);
    mailbox.note_document_event(DocumentEvent::Title);
    assert_eq!(mailbox.state.document_revision, 2);
}

#[test]
fn a_dead_process_is_reported_with_the_last_known_document() {
    let (wake, _receiver) = mpsc::channel(1);
    let mut mailbox = Mailbox {
        state: BrowserNavigationState {
            url: "https://saved.example/".into(),
            ..Default::default()
        },
        latest: Err("lost".into()),
        wake,
        awaiting_source: false,
        new_windows: VecDeque::new(),
    };
    mailbox.publish_failure(COREWEBVIEW2_PROCESS_FAILED_KIND(6));
    assert!(mailbox.latest.is_err());
    mailbox.publish_failure(COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED);
    let state = mailbox.latest.unwrap();
    assert_eq!(state.failure, Some(BrowserProcessFailure::Renderer));
    assert_eq!(state.url, "https://saved.example/");
}

#[test]
fn only_web_addresses_open_as_tabs() {
    assert!(opens_as_tab("https://claude.ai/chrome/installed"));
    assert!(opens_as_tab("HTTP://localhost:3000/"));
    assert!(!opens_as_tab("about:blank"));
    assert!(!opens_as_tab("blob:https://site.example/1"));
    assert!(!opens_as_tab("javascript:alert(1)"));
    assert!(!opens_as_tab(""));
}
