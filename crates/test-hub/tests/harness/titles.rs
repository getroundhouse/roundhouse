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
    let edit = seven.workspace_rename(&workspace, "  New\n title ").unwrap();
    assert_eq!(edit.visibility, client_core::Visibility::Applied);
    assert_eq!(edit.title.as_str(), "New title");
    assert_eq!(edit.revision, hub.workspace_record(&workspace).rev);
    assert_eq!(seven.session_rename(&chat, "Chat").unwrap().revision, hub.session(&chat).unwrap().rev);
    let asked = hub.asked();
    assert_eq!((asked.count("workspace_rename"), asked.count("session_rename")), (0, 0));

    let six = hub.connect("older").unwrap();
    assert!(six.application_client().is_none());
    assert_eq!(six.workspace_rename(&workspace, " Earlier\t build ").unwrap().title.as_str(), "Earlier build");
    assert_eq!(six.session_rename(&chat, "Earlier chat").unwrap().title.as_str(), "Earlier chat");
    assert_eq!((asked.count("workspace_rename"), asked.count("session_rename")), (1, 1));
    assert_eq!(hub.workspace_record(&workspace).title_source, TitleSource::ByHand);
    assert_eq!(hub.session(&chat).unwrap().title_source, TitleSource::ByHand);
}

#[test]
fn a_new_connection_cannot_confirm_local_visibility_for_a_previous_edit() {
    use std::time::Duration;

    use client_core::{Hub, Introduction};
    use test_hub::TestHub;

    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("aspen"), "elm");
    let connect = || hub.connector_with_seven()(&Introduction::from("desktop")).unwrap();
    let first = connect();
    let app = Hub::caught_up_on(&first);
    let feed = app.records().unwrap();
    let within = Duration::from_secs(5);
    waiting::thread::until(within, "first list", || feed.connected());

    let held = hub.wire().held_workspaces.clone();
    held.hold();
    let edit = app.rename_workspace(workspace.clone(), "Saved".into());
    waiting::thread::until(within, "workspace notice", || held.held() > 0);
    let committed = hub.workspace_record(&workspace);
    assert_eq!(committed.title.as_deref(), Some("Saved"));
    app.carry_on_to(&connect());
    waiting::thread::until(within, "replacement list", || feed.connected());
    let saved = edit.wait().unwrap();
    held.let_go();
    assert_eq!(saved.revision, committed.rev);
    assert_eq!(saved.title.as_str(), "Saved");
    assert_eq!(saved.visibility, client_core::Visibility::Unconfirmed);
    assert_eq!(feed.snapshot().workspace(&workspace), Some(&committed));
    assert_eq!(hub.asked().count("workspace_rename"), 0);
}
