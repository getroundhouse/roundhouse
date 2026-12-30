use std::time::Instant;

use protocol::client::chats::{ChatRename, Chats, ChatsClient};
use protocol::client::titles::RenameRefusal;
use protocol::client::v7::ClientToHub;
use protocol::client::workspaces::{WorkspaceRename, WorkspacesClient};
use protocol::model::{Title, TitleSource};
use rrpc::{Context, Error};

use super::{WAIT, hold_writer, pause_edit, revocable_service};
use crate::hub::tests::hub_in;
use crate::server::rpc::Service;
use crate::store::View;

fn chat(title: &str) -> ChatRename {
    ChatRename { id: "s".into(), title: title.into() }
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
    let stored = hub.store().chat(&"s".into()).unwrap();
    assert_eq!(stored.title_source, TitleSource::ByHand);
    assert_eq!(stored.title.as_deref(), Some("Alpha one"));
    assert_eq!(first, Ok(()));
    let mut feed = hub.store().watch(View::Meta("s".into()));
    assert_eq!(chats.rename(chat("Alpha one")).await.unwrap(), first);
    assert!(!feed.has_changed().unwrap());
    assert_eq!(chats.rename(chat("Beta")).await.unwrap(), Ok(()));
    assert!(feed.has_changed().unwrap());
    feed.borrow_and_update();
    let row = hub.store().chat(&"s".into()).unwrap();
    assert_eq!(row.title.as_deref(), Some("Beta"));
    assert!(row.rev > stored.rev);
    assert!(!feed.has_changed().unwrap());

    let missing = WorkspaceRename { id: "missing".into(), title: "x".into() };
    assert_eq!(workspaces.rename(missing).await.unwrap(), Err(RenameRefusal::Missing));
    let picker = hub.store().watch(View::Chats("w".into()));
    let index = hub.store().watch_index();
    let directory = index.waiting();
    let long = "界".repeat(Title::MOST_TYPED_CHARS);
    assert_eq!(workspaces.rename(workspace(&format!("  {long}\n"))).await.unwrap(), Ok(()));
    assert!(directory.has_changed().unwrap());
    assert!(!picker.has_changed().unwrap());
    let before = hub.store().current_rev().unwrap();
    for (text, refusal) in [
        (" \n\u{200b} ".to_string(), Err(RenameRefusal::EmptyTitle)),
        (format!("{long}x"), Err(RenameRefusal::TitleTooLong { maximum: 120 })),
    ] {
        assert_eq!(workspaces.rename(workspace(&text)).await.unwrap(), refusal);
        assert_eq!(chats.rename(chat(&text)).await.unwrap(), refusal);
    }
    assert_eq!(hub.store().current_rev().unwrap(), before);
    hub.store().delete_unused_chat(&"s".into()).unwrap().unwrap();
    assert_eq!(chats.rename(chat("new")).await.unwrap(), Err(RenameRefusal::Missing));
}

fn context(deadline: Instant) -> Context {
    let method = ClientToHub::spec().method("Chats.rename").unwrap();
    Context::incoming(method, deadline, None, false).unwrap()
}

async fn rename(service: &Service, cx: Context, request: ChatRename) -> rrpc::Result<Result<(), RenameRefusal>> {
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
    let (start, release) = pause_edit(&hub, "title ON chats");
    let mut feed = hub.store().watch(View::Meta("s".into()));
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
    assert!(feed.has_changed().unwrap());
    feed.borrow_and_update();
    let row = hub.store().chat(&"s".into()).unwrap();
    assert_eq!(row.title.as_deref(), Some("Admitted"));
}
