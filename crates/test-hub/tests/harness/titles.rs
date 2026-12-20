#[test]
fn a_missing_rename_leaves_both_titles_untouched_and_a_supported_edit_needs_no_feed() {
    use client_core::{ClientError, Introduction};
    use protocol::client::ErrorCode;
    use protocol::model::{SessionStatus, TitleSource};
    use test_hub::TestHub;

    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("aspen"), "elm");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let seven = hub.connector_with_seven()(&Introduction::from("desktop")).unwrap();

    let control = hub.connect("control").unwrap();
    assert!(control.workspace_rename(&workspace, "raw").unwrap_err().is_unsupported());
    assert!(control.session_rename(&chat, "raw").unwrap_err().is_unsupported());

    hub.wire().omit_next_seven("Workspaces.rename");
    hub.wire().omit_next_seven("Chats.rename");
    assert!(seven.workspace_rename(&workspace, "missing").unwrap_err().is_unsupported());
    assert!(seven.session_rename(&chat, "missing").unwrap_err().is_unsupported());
    assert!(hub.workspace_record(&workspace).title.is_none());
    assert!(hub.session(&chat).unwrap().title.is_none());

    let blank = seven.workspace_rename(&workspace, "  ");
    assert!(matches!(blank, Err(ClientError::Api(e)) if e.code == ErrorCode::InvalidRequest));
    seven.workspace_rename(&workspace, "  New\n title ").unwrap();
    seven.session_rename(&chat, "Chat").unwrap();
    let saved = hub.workspace_record(&workspace);
    assert_eq!(saved.title.as_deref(), Some("New title"));
    assert_eq!(saved.title_source, TitleSource::ByHand);
    let saved = hub.session(&chat).unwrap();
    assert_eq!(saved.title.as_deref(), Some("Chat"));
    assert_eq!(saved.title_source, TitleSource::ByHand);
}

#[test]
fn a_rename_returns_while_a_records_feed_is_paused() {
    use std::time::Duration;

    use client_core::{Hub, Introduction};
    use test_hub::TestHub;

    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("aspen"), "elm");
    let first = hub.connector_with_seven()(&Introduction::from("desktop")).unwrap();
    let app = Hub::caught_up_on(&first);
    let feed = app.records().unwrap();
    let within = Duration::from_secs(5);
    waiting::thread::until(within, "first list", || feed.connected());
    let before = hub.workspace_record(&workspace);

    let held = hub.wire().held_workspaces.clone();
    held.hold();
    let edit = app.rename_workspace(workspace.clone(), "Saved".into());
    app.commands().finished().recv_timeout(Duration::from_secs(2)).expect("the save waits only for the hub's reply");
    edit.wait().unwrap();

    waiting::thread::until(within, "workspace notice", || held.held() > 0);
    let committed = hub.workspace_record(&workspace);
    assert_eq!(committed.title.as_deref(), Some("Saved"));
    assert!(committed.rev > before.rev);
    assert_eq!(feed.snapshot().workspace(&workspace), Some(&before));
    held.let_go();
    waiting::thread::until(within, "the feed to apply the notice", || {
        feed.snapshot().workspace(&workspace) == Some(&committed)
    });
    assert_eq!(hub.asked().count("Workspaces.rename"), 1);
}
