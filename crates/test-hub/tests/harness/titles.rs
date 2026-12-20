#[test]
fn manual_titles_choose_one_protocol_even_without_a_records_feed() {
    use client_core::{ClientError, Introduction};
    use protocol::client::ErrorCode;
    use protocol::client::sessions::SessionRename;
    use protocol::client::workspaces::WorkspaceRename;
    use protocol::model::{SessionStatus, TitleSource};
    use test_hub::TestHub;

    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("aspen"), "elm");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let seven = hub.connector_with_seven()(&Introduction::from("desktop")).unwrap();
    for error in [
        seven.call(WorkspaceRename { id: workspace.clone(), title: "raw".into() }).unwrap_err(),
        seven.call(SessionRename { id: chat.clone(), title: "raw".into() }).unwrap_err(),
    ] {
        assert!(matches!(error, ClientError::Api(e) if e.code == ErrorCode::Unsupported));
    }
    let blank = seven.workspace_rename(&workspace, "  ");
    assert!(matches!(blank, Err(ClientError::Api(e)) if e.code == ErrorCode::InvalidRequest));
    seven.workspace_rename(&workspace, "  New\n title ").unwrap();
    seven.session_rename(&chat, "Chat").unwrap();
    assert_eq!(hub.workspace_record(&workspace).title.as_deref(), Some("New title"));
    assert_eq!(hub.session(&chat).unwrap().title.as_deref(), Some("Chat"));
    let asked = hub.asked();
    assert_eq!((asked.count("workspace_rename"), asked.count("session_rename")), (0, 0));

    let six = hub.connect("older").unwrap();
    assert!(six.application_client().is_none());
    six.workspace_rename(&workspace, " Earlier\t build ").unwrap();
    six.session_rename(&chat, "Earlier chat").unwrap();
    assert_eq!((asked.count("workspace_rename"), asked.count("session_rename")), (1, 1));
    let saved = hub.workspace_record(&workspace);
    assert_eq!(saved.title.as_deref(), Some("Earlier build"));
    assert_eq!(saved.title_source, TitleSource::ByHand);
    let saved = hub.session(&chat).unwrap();
    assert_eq!(saved.title.as_deref(), Some("Earlier chat"));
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
    assert_eq!(hub.asked().count("workspace_rename"), 0);
}
