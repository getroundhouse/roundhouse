use std::sync::Arc;
use std::time::Instant;

use protocol::client::ErrorCode;
use protocol::client::projects::{Projects, ProjectsClient, Rename, RenameOutcome};
use protocol::client::v7::ClientToHub;
use rrpc::{Context, Error, Update};
use rrpc_runtime::Limits;

use crate::hub::Hub;
use crate::hub::tests::hub_in;
use crate::incoming::AdmittedClient;
use crate::server::rpc::Service;
use crate::server::tests::{Pause, WAIT, application_session, hold_writer, pause_edit, summaries};
use crate::store::tests::project_summaries;

fn service(hub: &Arc<Hub>) -> (Service, AdmittedClient) {
    let client = AdmittedClient::for_test(hub);
    let service = Service {
        readers: Arc::default(),
        hub: hub.clone(),
        paired: None,
        activity: hub.updates.clients.connection().reports.clone(),
        access: client.access(),
        limits: Limits { frame_bytes: 256, page_bytes: 32, snapshot_bytes: 1024, ..Limits::default() },
        #[cfg(feature = "testing")]
        pause: None,
    };
    (service, client)
}

fn rename(name: &str) -> Rename {
    Rename { project: "r".into(), name: name.into() }
}

async fn local_rename(service: &Service, cx: Context, request: Rename) -> rrpc::Result<RenameOutcome> {
    service.rename(cx, request).await?.into_reply()
}

fn context() -> Context {
    context_until(Instant::now() + WAIT)
}
fn context_until(deadline: Instant) -> Context {
    let method = ClientToHub::spec().method("Projects.rename").unwrap();
    Context::incoming(method, deadline, None, false).unwrap()
}

async fn disconnect(hub: &Arc<Hub>, client: AdmittedClient) -> tokio::task::JoinHandle<()> {
    let access = client.access();
    let open = hub.remote.connection_count(&access.key);
    let leaving = tokio::spawn(client.serve_local(hub.clone(), tokio::io::empty(), tokio::io::sink()));
    // Recording last seen still needs the writer held by this test.
    waiting::task::until(WAIT, "old connection still registered", || {
        hub.remote.connection_count(&access.key) == open - 1
    })
    .await;
    assert_eq!(access.authorize_registered().unwrap_err().code, ErrorCode::Unavailable);
    assert!(access.authorize().is_ok());
    leaving
}

#[tokio::test]
async fn a_queued_rename_loses_its_connection_even_if_the_same_device_keeps_reading() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (editing, client) = service(&hub);
    let (sibling, _other) = service(&hub);
    let request = rename("Queued");
    let cx = context();
    let before = project_summaries(hub.store());
    let changes = hub.project_changes();
    let mut feed = hub.subscribe_feed();
    let (release, writer) = hold_writer(&hub).await;

    {
        let mut call = std::pin::pin!(local_rename(&editing, cx.clone(), request.clone()));
        assert!(call.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
    }
    assert_eq!(hub.status().requests, 1);
    let leaving = disconnect(&hub, client).await;
    assert_eq!(summaries(&hub, &sibling.access).await.unwrap(), before);
    release.send(()).unwrap();
    writer.await.unwrap();
    tokio::time::timeout(WAIT, leaving).await.unwrap().unwrap();
    waiting::task::until(WAIT, "rename did not finish", || hub.status().requests == 0).await;

    assert_eq!(project_summaries(hub.store()), before);
    assert!(!changes.has_changed().unwrap());
    assert!(feed.try_recv().is_err());

    let reply = local_rename(&sibling, cx.clone(), request.clone()).await.unwrap();
    assert!(changes.has_changed().unwrap());
    assert_eq!(local_rename(&editing, cx.clone(), request.clone()).await, Err(Error::Unavailable));
    assert_eq!(local_rename(&sibling, cx, request).await.unwrap(), reply);
}

#[tokio::test]
async fn a_rename_waiting_for_the_writer_expires_without_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (service, _client) = service(&hub);
    let before = project_summaries(hub.store());
    let waiting = hub.project_changes();
    let (release, writer) = hold_writer(&hub).await;
    let request = rename("Too late");
    // `Store::rename` waits on `parking_lot::Mutex::try_lock_until`, which takes `std::time::Instant` with no
    // injectable clock.
    let deadline = Instant::now() + std::time::Duration::from_millis(50);
    let cx = context_until(deadline);
    let result = waiting::task::for_signal(
        "the deadline releases the waiting task",
        local_rename(&service, cx.clone(), request.clone()),
    )
    .await;
    release.send(()).unwrap();
    writer.await.unwrap();
    assert_eq!(result, Err(Error::Timeout));
    // The blocking pool itself may have consumed the budget before the lock was even attempted.
    assert_eq!(local_rename(&service, cx, request).await, Err(Error::Timeout));
    assert_eq!(project_summaries(hub.store()), before);
    assert!(!waiting.has_changed().unwrap());
}

#[tokio::test]
async fn an_admitted_rename_still_counts_for_shutdown_after_its_waiter_leaves() {
    use protocol::client::HubNotice;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (start, release) = pause_edit(&hub, "name ON projects");
    let mut feed = hub.subscribe_feed();
    let changes = hub.project_changes();
    let (service, client) = service(&hub);
    let request = rename("Admitted");
    let cx = context();
    let call = tokio::spawn(async move { local_rename(&service, cx, request).await });
    tokio::time::timeout(WAIT, start.notified()).await.unwrap();
    call.abort();
    assert!(call.await.unwrap_err().is_cancelled());
    let leaving = disconnect(&hub, client).await;
    assert_ne!(hub.status().requests, 0);
    hub.request_restart();
    release.send(()).unwrap();
    tokio::time::timeout(WAIT, leaving).await.unwrap().unwrap();
    assert!(changes.has_changed().unwrap());
    let notice = tokio::time::timeout(WAIT, feed.recv()).await.unwrap().unwrap();
    let HubNotice::Project(project) = notice.as_ref() else { panic!() };
    assert_eq!(project.name, "Admitted");
    tokio::time::timeout(WAIT, hub.shutdown.notified()).await.unwrap();
    assert_eq!(hub.status().requests, 0);
}

#[tokio::test]
async fn a_long_name_can_be_saved_with_a_small_reply() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (service, _client) = service(&hub);
    let waiting = hub.project_changes();
    let request = rename(&"a".repeat(240));

    assert_eq!(local_rename(&service, context(), request.clone()).await, Ok(RenameOutcome::Renamed));
    assert!(waiting.has_changed().unwrap());
    assert_eq!(hub.store().get_project(&request.project).unwrap().name, request.name);
}

#[tokio::test]
async fn a_new_rename_can_succeed_after_the_project_appears() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (service, _client) = service(&hub);
    let missing = Rename { project: "later".into(), name: "Alpha".into() };
    let cx = context();
    let refused = Ok(RenameOutcome::ProjectMissing);
    assert_eq!(local_rename(&service, cx.clone(), missing.clone()).await, refused);
    let added = hub.store().add_project(&missing.project, &"rep".into(), "original", "/later", 0).unwrap();
    assert_eq!(local_rename(&service, cx, missing).await, Ok(RenameOutcome::Renamed));
    let waiting = hub.project_changes();
    for (name, reason) in [("   ", RenameOutcome::EmptyName), ("a\nb", RenameOutcome::ControlCharacter)] {
        let request = rename(name);
        let cx = context();
        let reply = local_rename(&service, cx.clone(), request.clone()).await.unwrap();
        assert_eq!(reply, reason);
        assert_eq!(local_rename(&service, cx, request).await.unwrap(), reply);
    }
    assert!(!waiting.has_changed().unwrap());
    assert_eq!(hub.store().get_project(&added.id).unwrap().name, "Alpha");
}

#[tokio::test]
async fn the_page_in_flight_keeps_its_old_names_and_a_rename_reorders_the_whole_list() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (handler, _client) = service(&hub);
    let initial = "z".repeat(500);
    let _ = hub.apply_rename(handler.access.clone(), rename(&initial)).await.unwrap();
    hub.store().add_project(&"another".into(), &"rep".into(), "Beta", "/another", 0).unwrap();
    let pause = Arc::new(Pause::default());
    let reader_session = application_session(handler, Some(pause.clone()));
    let reader = ProjectsClient::new(reader_session.client());
    let (writing, _writer) = service(&hub);
    let writer_session = application_session(writing, None);
    let writer = ProjectsClient::new(writer_session.client());
    let opening = tokio::spawn(reader.summaries().watch());
    tokio::time::timeout(WAIT, pause.started.notified()).await.unwrap();
    assert_eq!(writer.rename(rename("Alpha")).await.unwrap(), RenameOutcome::Renamed);
    let latest = writer.summaries().snapshot().await.unwrap();
    assert_eq!(latest.projects[0].name, "Alpha");
    assert_eq!(latest.projects[1].name, "Beta");
    pause.resume.notify_one();
    let mut watch = opening.await.unwrap().unwrap();
    assert_eq!(watch.initial.projects[1].name, initial);
    let update = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap();
    let Update::Value(list) = update else { panic!() };
    assert_eq!(list, latest);
    assert_eq!(watch.through(), latest.through.get());

    let added = hub.store().add_project(&"third".into(), &"third-repo".into(), "Beta", "/third", 0).unwrap();
    let update = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap();
    let Update::Value(list) = update else { panic!() };
    assert_eq!(list.through, hub.store().current_rev().unwrap());
    assert_eq!(list.projects[..2], latest.projects);
    assert_eq!(list.projects[2].id, added.id);

    let archived = hub.store().set_archived(&added.id, added.rev, true).unwrap();
    let update = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap();
    let Update::Value(list) = update else { panic!() };
    assert_eq!(list.through, archived.rev);
    assert_eq!(list.projects, latest.projects);
}

#[tokio::test]
async fn a_large_update_relists_or_stops_without_claiming_unapplied_progress() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (handler, _client) = service(&hub);
    let access = handler.access.clone();
    let api_session = application_session(handler, None);
    let api = ProjectsClient::new(api_session.client());
    let mut watch = api.summaries().watch().await.unwrap();
    let large = rename(&"A".repeat(512));
    assert_eq!(api.rename(large.clone()).await, Err(Error::TooLarge));
    assert_eq!(api.summaries().snapshot().await.unwrap(), watch.initial);
    let _ = hub.apply_rename(access.clone(), large).await.unwrap();
    let update = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap();
    let Update::Replace(list) = update else { panic!() };
    assert_eq!(list.projects[0].name.len(), 512);
    let applied = watch.through();
    let _ = hub.apply_rename(access, rename(&"B".repeat(1024))).await.unwrap();
    assert!(matches!(tokio::time::timeout(WAIT, watch.next()).await.unwrap(), Err(Error::TooLarge)));
    assert_eq!(watch.through(), applied);
    assert_eq!(api.summaries().snapshot().await, Err(Error::TooLarge));
}

#[tokio::test]
async fn a_project_list_larger_than_the_wire_frame_relists_up_to_the_snapshot_limit() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (mut handler, _client) = service(&hub);
    handler.limits = Limits::default();
    let limits = handler.limits;
    let access = handler.access.clone();
    let api_session = application_session(handler, None);
    let api = ProjectsClient::new(api_session.client());
    let left = "A".repeat(limits.frame_bytes / 2);
    let right = "B".repeat(limits.frame_bytes / 2);
    let _ = hub.apply_rename(access.clone(), rename(&left)).await.unwrap();
    let mut watch = api.summaries().watch().await.unwrap();
    assert_eq!(watch.initial.projects.len(), 1);

    // Each row fits in a frame. Together with the envelope, the list needs a fresh snapshot.
    let added = hub.store().add_project(&"other".into(), &"rep".into(), &right, "/other", 0).unwrap();
    let update = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap();
    let Update::Replace(list) = update else { panic!() };
    let applied = hub.store().current_rev().unwrap();
    assert_eq!(list.through, applied);
    assert_eq!(list.projects[1].id, added.id);
    assert!(list.projects[0].name == left && list.projects[1].name == right);
    assert_eq!(watch.through(), applied.get());

    let huge = rename(&"C".repeat(limits.snapshot_bytes - right.len()));
    let _ = hub.apply_rename(access, huge).await.unwrap();
    assert!(matches!(tokio::time::timeout(WAIT, watch.next()).await.unwrap(), Err(Error::TooLarge)));
    assert_eq!(watch.through(), applied.get());
    assert_eq!(api.summaries().snapshot().await, Err(Error::TooLarge));
}
