#![cfg(test)]

use std::task::{Context, Waker};

use protocol::client::titles::RenameRefusal;
use rrpc::Error;
use test_hub::{Turn, rename_chat, rename_workspace};

fn wait_for_drain(mut drain: client_core::Work, what: &str) {
    waiting::thread::wait(what, || drain.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_ready());
}

#[test]
fn a_missing_rename_leaves_both_titles_untouched_and_a_supported_edit_needs_no_feed() {
    use client_core::Introduction;
    use protocol::model::TitleSource;
    use test_hub::TestHub;

    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("aspen"), "elm");
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    let seven = hub.connector_with_seven()(&Introduction::from("desktop")).unwrap();

    let control = hub.connector()(&"control".into()).unwrap();
    assert_eq!(control.send(rename_workspace(&workspace, "raw")).wait(), Err(Error::Unsupported));
    assert_eq!(control.send(rename_chat(&chat, "raw")).wait(), Err(Error::Unsupported));

    hub.wire().omit_next_seven("Workspaces.rename");
    hub.wire().omit_next_seven("Chats.rename");
    assert_eq!(seven.send(rename_workspace(&workspace, "missing")).wait(), Err(Error::Unsupported));
    assert_eq!(seven.send(rename_chat(&chat, "missing")).wait(), Err(Error::Unsupported));
    assert!(hub.workspace_record(&workspace).title.is_none());
    assert!(hub.meta(&chat).title.is_none());

    assert_eq!(seven.send(rename_workspace(&workspace, "  ")).wait(), Ok(Err(RenameRefusal::EmptyTitle)));
    assert_eq!(seven.send(rename_workspace(&workspace, "  New\n title ")).wait(), Ok(Ok(())));
    assert_eq!(seven.send(rename_chat(&chat, "Chat")).wait(), Ok(Ok(())));
    let saved = hub.workspace_record(&workspace);
    assert_eq!(saved.title.as_deref(), Some("New title"));
    assert_eq!(saved.title_source, TitleSource::ByHand);
    let saved = hub.meta(&chat);
    assert_eq!(saved.title.as_deref(), Some("Chat"));
    assert_eq!(hub.chat_row(&chat).1.title_source, TitleSource::ByHand);
}

#[test]
fn a_rename_returns_while_a_records_feed_is_paused() {
    use client_core::{Hub, Introduction};
    use test_hub::TestHub;

    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("aspen"), "elm");
    let first = hub.connector_with_seven()(&Introduction::from("desktop")).unwrap();
    let app = Hub::caught_up_on(&first);
    let feed = app.records().unwrap();
    waiting::thread::wait("first list", || feed.snapshot().workspaces_loaded());
    let before = feed.snapshot().workspace(&workspace).unwrap().clone();

    let held = hub.wire().held_workspaces.clone();
    held.hold();
    let edit = app.send(rename_workspace(&workspace, "Saved"));
    assert!(app.commands().finished().try_recv().is_ok(), "rRPC rename must not rely on the legacy command counter");
    let drain = app.drain_commands().expect("Client 7 connection attaches a command drain");
    wait_for_drain(drain, "the rename to finish while the records feed is paused");
    assert_eq!(edit.wait(), Ok(Ok(())));

    waiting::thread::wait("workspace list update", || held.held() > 0);
    let committed = test_hub::listed_workspaces(&first).get(&workspace).unwrap().clone();
    assert_eq!(committed.title.as_deref(), Some("Saved"));
    assert!(committed.rev > before.rev);
    assert_eq!(feed.snapshot().workspace(&workspace), Some(&before));
    held.let_go();
    waiting::thread::wait("the feed to apply the rename", || feed.snapshot().workspace(&workspace) == Some(&committed));
    assert_eq!(hub.asked().count("Workspaces.rename"), 1);
}

#[test]
fn drain_retains_a_standalone_client_seven_connection_until_done_or_dropped() {
    use client_core::Hub;
    use test_hub::TestHub;

    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("aspen"), "elm");

    let (first_conn, first_link) = hub.connect_seven_only().unwrap();
    let first_app = Hub::caught_up_on(&first_conn);
    let first_rename = hub.wire().hold_next_seven_handler("Workspaces.rename");
    drop(first_app.send(rename_workspace(&workspace, "Kept")));
    waiting::thread::wait("first rename handler", || first_rename.held() == 1);
    assert_eq!(hub.workspace_record(&workspace).title, None);

    let drain = first_app.drain_commands().expect("Client 7 connection attaches a command drain");
    drop(first_app);
    drop(first_conn);
    assert!(!first_link.is_closed(), "the drain still owns the link");
    assert_eq!(first_rename.held(), 1, "drain must keep the standalone Client 7 connection alive");
    assert_eq!(hub.workspace_record(&workspace).title, None);

    first_rename.let_go();
    wait_for_drain(drain, "the rename to finish after releasing the handler");
    assert!(first_link.is_closed(), "completed drain kept the connection alive");
    assert_eq!(hub.workspace_record(&workspace).title.as_deref(), Some("Kept"));

    let (second_conn, second_link) = hub.connect_seven_only().unwrap();
    let second_app = Hub::caught_up_on(&second_conn);
    let second_rename = hub.wire().hold_next_seven_handler("Workspaces.rename");
    drop(second_app.send(rename_workspace(&workspace, "Second")));
    waiting::thread::wait("second rename handler", || second_rename.held() == 1);

    let drain = second_app.drain_commands().expect("Client 7 connection attaches a command drain");
    drop(second_app);
    drop(second_conn);
    assert!(!second_link.is_closed(), "the drain still owns the link");
    assert_eq!(second_rename.held(), 1);
    drop(drain);
    assert!(second_link.is_closed(), "dropped drain kept the connection alive");
    assert_eq!(second_rename.held(), 1, "closing the connection stopped a rename the hub had started");
    second_rename.let_go();
}
