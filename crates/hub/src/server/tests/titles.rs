use std::time::Instant;

use protocol::client::sessions::SessionRename;
use protocol::client::titles::{Chats, ChatsClient, RenameOutcome, WorkspacesClient};
use protocol::client::v7::ClientToHub;
use protocol::client::workspaces::WorkspaceRename;
use protocol::client::{ClientRequest, ClientResponse, HubNotice, ReplyOutcome};
use protocol::model::{Title, TitleSource};
use rrpc::{Context, Error};

use super::{Connection, WAIT, hold_writer, pause_edit, revocable_service, unread_connection, unread_greeting};
use crate::hub::tests::{hub_in, hub_in_again};
use crate::server::dispatch;
use crate::server::rpc::Service;

fn chat(title: &str) -> SessionRename {
    SessionRename { id: "s".into(), title: title.into() }
}

fn workspace(title: &str) -> WorkspaceRename {
    WorkspaceRename { id: "w".into(), title: title.into() }
}

#[tokio::test]
async fn a_manual_title_changes_once_and_a_later_edit_replaces_it() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let api = hub.seven_for_test("device", tokio::runtime::Handle::current());
    let chats = ChatsClient::new(api.clone());
    let workspaces = WorkspacesClient::new(api);
    let first = chats.rename(chat("  Alpha\n one ")).await.unwrap();
    let stored = hub.store().get_session(&"s".into()).unwrap().session;
    assert_eq!(stored.title_source, TitleSource::ByHand);
    assert_eq!(stored.title.as_deref(), Some("Alpha one"));
    assert_eq!(first, RenameOutcome::Renamed);
    let mut feed = hub.subscribe_feed();
    assert_eq!(chats.rename(chat("Alpha one")).await.unwrap(), first);
    assert!(feed.try_recv().is_err());
    assert_eq!(chats.rename(chat("Beta")).await.unwrap(), RenameOutcome::Renamed);
    let notice = feed.try_recv().unwrap();
    let HubNotice::Session(row) = notice.as_ref() else { panic!() };
    assert_eq!(row.title.as_deref(), Some("Beta"));
    assert!(row.rev > stored.rev);
    assert!(feed.try_recv().is_err());

    let long = "界".repeat(Title::MOST_TYPED_CHARS);
    assert_eq!(workspaces.rename(workspace(&format!("  {long}\n"))).await.unwrap(), RenameOutcome::Renamed);
    let before = hub.store().current_rev().unwrap();
    for (text, refusal) in [
        (" \n\u{200b} ".to_string(), RenameOutcome::EmptyTitle),
        (format!("{long}x"), RenameOutcome::TitleTooLong { maximum: 120 }),
    ] {
        assert_eq!(workspaces.rename(workspace(&text)).await.unwrap(), refusal);
        assert_eq!(chats.rename(chat(&text)).await.unwrap(), refusal);
    }
    assert_eq!(hub.store().current_rev().unwrap(), before);
    hub.store().delete_unused_session(&"s".into()).unwrap().unwrap();
    assert_eq!(chats.rename(chat("new")).await.unwrap(), RenameOutcome::Missing);
}

#[tokio::test]
async fn old_receipts_still_answer_with_current_records_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (control, _registered) = unread_connection();
    let hub = hub_in(dir.path());
    let old = || {
        [
            ("chat", ClientRequest::SessionRename(chat("Old chat"))),
            ("workspace", ClientRequest::WorkspaceRename(workspace("Old workspace"))),
        ]
    };
    for (id, request) in old() {
        dispatch::handle::<ClientResponse>(&hub, &control, unread_greeting(Some(id)), request).await.unwrap();
    }
    let latest = [
        ClientResponse::Session(hub.session_rename("s".into(), "Later chat").await.unwrap()),
        ClientResponse::Workspace(hub.workspace_rename("w".into(), "Later workspace").await.unwrap()),
    ];
    drop(hub);
    let hub = hub_in_again(dir.path());
    let mut feed = hub.subscribe_feed();
    // A fresh hub has no last-sent revisions that could hide a duplicate publication.
    let same = ClientRequest::SessionRename(chat("Later chat"));
    let row = dispatch::handle::<ClientResponse>(&hub, &control, unread_greeting(Some("same")), same).await;
    assert_eq!(row.unwrap(), latest[0]);
    let workspace = hub.workspace_rename("w".into(), "Later workspace").await.unwrap();
    assert_eq!(ClientResponse::Workspace(workspace), latest[1]);
    assert!(feed.try_recv().is_err());
    for ((id, request), current) in old().into_iter().zip(latest) {
        let reply = dispatch::handle::<ClientResponse>(&hub, &control, unread_greeting(Some(id)), request).await;
        assert_eq!(reply.unwrap(), current);
    }
    assert!(feed.try_recv().is_err());
}

#[tokio::test]
async fn six_keeps_its_registration_while_draining_but_loses_it_on_revocation() {
    for revoke in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let mut connection = Connection::greeted(&hub, 6).await;
        let mut feed = hub.subscribe_feed();
        let before = hub.store().get_session(&"s".into()).unwrap().session;
        let (release, writer) = hold_writer(&hub).await;
        connection.write(1, &ClientRequest::SessionRename(chat("Waiting"))).await;
        waiting::task::until(WAIT, "the hub never took the edit", || hub.status().requests == 1).await;
        connection.end_input().await;
        waiting::task::until(WAIT, "the reader stayed open", || hub.updates.clients.none()).await;
        let key = "a-test-key".into();
        assert_eq!(hub.remote.connection_count(&key), 1);
        if revoke {
            let (manager, _registered) = crate::incoming::ClientAccess::for_test("manager");
            let (revoked, ()) = tokio::join!(hub.revoke_device(&manager, key), async {
                connection.until_closed().await;
                release.send(()).unwrap();
            });
            revoked.unwrap();
            assert!(connection.sent.is_empty());
        } else {
            release.send(()).unwrap();
            let ReplyOutcome::Response(ClientResponse::Session(row)) = connection.reply_to(1).await else { panic!() };
            assert_eq!(row.title.as_deref(), Some("Waiting"));
            assert_eq!(feed.try_recv().unwrap().as_ref(), &HubNotice::Session(row));
        }
        writer.await.unwrap();
        waiting::task::until(WAIT, "the edit stayed counted", || hub.status().requests == 0).await;
        if revoke {
            assert_eq!(hub.store().get_session(&"s".into()).unwrap().session, before);
            assert!(feed.try_recv().is_err());
        }
    }
}

#[tokio::test]
async fn revoking_six_after_admission_keeps_the_edit_and_publication_counted() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut connection = Connection::greeted(&hub, 6).await;
    let mut feed = hub.subscribe_feed();
    let (start, release) = pause_edit(&hub, "title ON workspaces");
    connection.write(1, &ClientRequest::WorkspaceRename(workspace("Admitted"))).await;
    tokio::time::timeout(WAIT, start.notified()).await.unwrap();
    let (manager, _registered) = crate::incoming::ClientAccess::for_test("manager");
    let (revoked, ()) = tokio::join!(hub.revoke_device(&manager, "a-test-key".into()), async {
        connection.until_closed().await;
        assert_eq!(hub.status().requests, 2, "the edit and the revocation");
        release.send(()).unwrap();
    });
    revoked.unwrap();
    assert!(connection.sent.is_empty());
    waiting::task::until(WAIT, "the edit stayed counted", || hub.status().requests == 0).await;
    let row = hub.store().get_workspace(&"w".into()).unwrap();
    assert_eq!(row.title.as_deref(), Some("Admitted"));
    assert_eq!(feed.try_recv().unwrap().as_ref(), &HubNotice::Workspace(row));
}

fn context(deadline: Instant) -> Context {
    let method = ClientToHub::spec().method("Chats.rename").unwrap();
    Context::incoming(method, deadline, None, false).unwrap()
}

async fn rename(service: &Service, cx: Context, request: SessionRename) -> rrpc::Result<RenameOutcome> {
    Chats::rename(service, cx, request).await?.into_reply()
}

#[tokio::test]
async fn a_waiting_title_edit_needs_the_original_registration_at_the_writer() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let open = hub.updates.clients.connection();
    let (live, _registered) = revocable_service(hub.clone(), &open);
    let request = chat("Only once");
    let cx = context(Instant::now() + WAIT);
    let (release, writer) = hold_writer(&hub).await;
    let expired = context(Instant::now());
    assert_eq!(rename(&live, expired, request.clone()).await, Err(Error::Timeout));
    release.send(()).unwrap();
    writer.await.unwrap();
    let (editing, registration) = revocable_service(hub.clone(), &open);
    let before = hub.store().current_rev().unwrap();
    let (release, writer) = hold_writer(&hub).await;
    let mut call = std::pin::pin!(rename(&editing, cx.clone(), request.clone()));
    assert!(call.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
    drop(registration);
    release.send(()).unwrap();
    writer.await.unwrap();
    assert_eq!(call.await, Err(Error::Unavailable));
    assert_eq!(hub.store().current_rev().unwrap(), before);
    let (revoked, registration) = revocable_service(hub.clone(), &open);
    registration.send_replace(true);
    assert_eq!(rename(&revoked, cx, request).await, Err(Error::Unauthorized));
}

#[tokio::test]
async fn an_admitted_title_edit_still_counts_through_publication_after_the_caller_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (start, release) = pause_edit(&hub, "title ON sessions");
    let mut feed = hub.subscribe_feed();
    let (editing, registration) = revocable_service(hub.clone(), &hub.updates.clients.connection());
    let request = chat("Admitted");
    let cx = context(Instant::now() + WAIT);
    let call = tokio::spawn(async move { rename(&editing, cx, request).await });
    tokio::time::timeout(WAIT, start.notified()).await.unwrap();
    call.abort();
    assert!(call.await.unwrap_err().is_cancelled());
    drop(registration);
    assert_eq!(hub.status().requests, 1);
    release.send(()).unwrap();
    waiting::task::until(WAIT, "title edit did not finish", || hub.status().requests == 0).await;
    let notice = feed.try_recv().unwrap();
    let HubNotice::Session(row) = notice.as_ref() else { panic!() };
    assert_eq!(row.title.as_deref(), Some("Admitted"));
}
