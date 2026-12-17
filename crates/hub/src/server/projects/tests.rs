use std::sync::Arc;
use std::time::{Instant, SystemTime};

use protocol::client::ErrorCode;
use protocol::client::projects::{Projects, ProjectsClient, Rename, RenameOutcome};
use protocol::client_to_hub::ClientToHub;
use rrpc::{Context, Error, OperationId, Reply, Update};
use rrpc_runtime::{Limits, Pipe, Server, Session, Transport};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, duplex, split};
use tokio::sync::Notify;

use crate::hub::tests::hub_in;
use crate::hub::{Counted, Hub};
use crate::incoming::AdmittedClient;
use crate::server::rpc::Service;
use crate::server::tests::WAIT;

fn service(hub: &Arc<Hub>) -> (Service, AdmittedClient) {
    let client = AdmittedClient::for_test(hub);
    let service = Service {
        hub: hub.clone(),
        paired: None,
        activity: hub.updates.clients.connection().reports.clone(),
        access: client.access(),
        limits: Limits { frame_bytes: 256, page_bytes: 32, snapshot_bytes: 1024, ..Limits::default() },
    };
    (service, client)
}

fn rename(name: &str) -> Rename {
    Rename { project: "r".into(), name: name.into() }
}

async fn local_rename(service: &Service, cx: Context, request: Rename) -> rrpc::Result<Reply<RenameOutcome>> {
    service.rename(cx, request).await?.into_reply()
}

fn context(key: &[u8], request: &Rename) -> Context {
    context_until(key, request, Instant::now() + WAIT)
}

fn context_until(key: &[u8], request: &Rename, deadline: Instant) -> Context {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
    let id = OperationId::new(key.into(), now.as_millis().try_into().unwrap()).unwrap();
    let method = ClientToHub::spec().method("Projects.rename").unwrap();
    Context::incoming(method, deadline, Some(id), &rrpc::encode((request,)).unwrap(), None, false).unwrap()
}

async fn hold_writer(hub: &Hub) -> (std::sync::mpsc::Sender<()>, tokio::task::JoinHandle<()>) {
    let (locked, ready) = tokio::sync::oneshot::channel();
    let (release, held) = std::sync::mpsc::channel();
    let store = hub.store().clone();
    let writer = tokio::task::spawn_blocking(move || {
        let _lock = store.holding_writes();
        locked.send(()).unwrap();
        held.recv_timeout(WAIT).unwrap();
    });
    tokio::time::timeout(WAIT, ready).await.unwrap().unwrap();
    (release, writer)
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
    let cx = context(b"queued", &request);
    let id = cx.operation().unwrap().id();
    let key = editing.access.rename_key(id.key(), Some(id.issued_ms()), &request).unwrap();
    let before = hub.store().project_summaries().unwrap();
    let changes = hub.project_changes();
    let mut feed = hub.subscribe_feed();
    let (release, writer) = hold_writer(&hub).await;

    {
        let mut call = std::pin::pin!(local_rename(&editing, cx.clone(), request.clone()));
        assert!(call.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
    }
    assert_eq!(hub.status().requests, 1);
    let leaving = disconnect(&hub, client).await;
    assert_eq!(hub.project_summaries(&sibling.access).await.unwrap(), before);
    release.send(()).unwrap();
    writer.await.unwrap();
    tokio::time::timeout(WAIT, leaving).await.unwrap().unwrap();
    waiting::task::until(WAIT, "rename did not finish", || hub.status().requests == 0).await;

    assert_eq!(hub.store().project_summaries().unwrap(), before);
    assert!(hub.recorded(key.operation).await.unwrap().is_none());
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
    let before = hub.store().project_summaries().unwrap();
    let waiting = hub.project_changes();
    let (release, writer) = hold_writer(&hub).await;
    let request = rename("Too late");
    let deadline = Instant::now() + std::time::Duration::from_millis(50);
    let cx = context_until(b"queued", &request, deadline);
    let result = tokio::time::timeout(WAIT / 2, local_rename(&service, cx.clone(), request.clone())).await;
    release.send(()).unwrap();
    writer.await.unwrap();
    assert_eq!(result.expect("the deadline releases the waiting task"), Err(Error::Timeout));
    // The blocking pool itself may have consumed the budget before the lock was even attempted.
    assert_eq!(local_rename(&service, cx, request).await, Err(Error::Timeout));
    assert_eq!(hub.store().project_summaries().unwrap(), before);
    assert!(!waiting.has_changed().unwrap());
}

#[tokio::test]
async fn an_admitted_rename_still_counts_for_shutdown_after_its_waiter_leaves() {
    use protocol::client::HubNotice;
    use rusqlite::functions::FunctionFlags;

    use crate::store::SavedRename;
    use crate::store::operations::Saved;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let start = Arc::new(Notify::new());
    let entered = start.clone();
    let (release, held) = std::sync::mpsc::channel();
    {
        let writer = hub.store().holding_writes();
        writer
            .create_scalar_function("pause_edit", 0, FunctionFlags::SQLITE_INNOCUOUS, move |_| {
                entered.notify_one();
                held.recv_timeout(WAIT).unwrap();
                Ok(0)
            })
            .unwrap();
        writer
            .execute_batch(
                "CREATE TEMP TRIGGER pause BEFORE UPDATE OF name ON projects
            BEGIN SELECT pause_edit(); END",
            )
            .unwrap();
    }
    let mut feed = hub.subscribe_feed();
    let changes = hub.project_changes();
    let (service, client) = service(&hub);
    let request = rename("Admitted");
    let cx = context(b"admitted", &request);
    let id = cx.operation().unwrap().id();
    let key = service.access.rename_key(id.key(), Some(id.issued_ms()), &request).unwrap();
    let call = tokio::spawn(async move { local_rename(&service, cx, request).await });
    tokio::time::timeout(WAIT, start.notified()).await.unwrap();
    call.abort();
    assert!(call.await.unwrap_err().is_cancelled());
    let leaving = disconnect(&hub, client).await;
    let stop = Counted::request(&hub);
    let during = hub.shutdown_if_idle();
    drop(stop);
    release.send(()).unwrap();
    tokio::time::timeout(WAIT, leaving).await.unwrap().unwrap();
    assert!(changes.has_changed().unwrap());
    let notice = tokio::time::timeout(WAIT, feed.recv()).await.unwrap().unwrap();
    let HubNotice::Project(project) = notice.as_ref() else { panic!() };
    assert_eq!(project.name, "Admitted");
    let saved = SavedRename::Renamed { name: project.name.clone(), revision: project.rev };
    assert_eq!(hub.recorded(key.operation).await.unwrap(), Some(Saved::Rename(saved)));
    assert_eq!(during.unwrap_err().code, ErrorCode::Conflict);
    hub.request_restart(0);
    tokio::time::timeout(WAIT, hub.shutdown.notified()).await.unwrap();
    assert_eq!(hub.status().requests, 0);
}

#[tokio::test]
async fn the_reply_envelope_must_fit_before_the_writer_can_commit() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (mut service, _client) = service(&hub);
    let old = hub.project_summaries(&service.access).await.unwrap();
    let waiting = hub.project_changes();
    let request = rename(&"a".repeat(240));
    let outcome = RenameOutcome::Renamed { name: request.name.clone() };
    service.limits.frame_bytes = rrpc::encode(Reply::committed(outcome, u64::MAX)).unwrap().len();
    let cx = context(b"oversized", &request);
    assert_eq!(local_rename(&service, cx.clone(), request.clone()).await, Err(Error::TooLarge));
    assert!(!waiting.has_changed().unwrap());
    assert_eq!(hub.project_summaries(&service.access).await.unwrap(), old);
    service.limits = Limits::default();
    assert!(local_rename(&service, cx, request).await.unwrap().revision.is_some());
}

#[tokio::test]
async fn refused_renames_keep_their_answers_after_the_project_appears() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (service, _client) = service(&hub);
    let missing = Rename { project: "later".into(), name: "Alpha".into() };
    let cx = context(b"missing", &missing);
    let refused = Ok(Reply::new(RenameOutcome::ProjectMissing));
    assert_eq!(local_rename(&service, cx.clone(), missing.clone()).await, refused);
    let added = hub.store().add_project(&missing.project, &"rep".into(), "original", "/later", 0).unwrap();
    let waiting = hub.project_changes();
    assert_eq!(local_rename(&service, cx, missing).await, refused);
    for (name, reason) in [("   ", RenameOutcome::EmptyName), ("a\nb", RenameOutcome::ControlCharacter)] {
        let request = rename(name);
        let cx = context(name.as_bytes(), &request);
        let reply = local_rename(&service, cx.clone(), request.clone()).await.unwrap();
        assert_eq!(reply, Reply::new(reason));
        assert_eq!(local_rename(&service, cx, request).await.unwrap(), reply);
    }
    assert!(!waiting.has_changed().unwrap());
    assert_eq!(hub.store().get_project(&added.id).unwrap(), added);
}

#[tokio::test]
async fn neither_protocol_may_repeat_a_rename_without_its_original_evidence() {
    use protocol::client::records::ProjectRename;

    use crate::retries::digest;
    use crate::store::operations::Operation;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (service, _client) = service(&hub);
    let old = ProjectRename { id: "r".into(), name: "Alpha".into() };
    let invocation = protocol::client::ClientRequest::ProjectRename(old.clone());
    let key = digest(&(None::<&str>, "project_rename", None::<&str>, "old")).unwrap();
    let legacy = Operation::new(key, digest(&invocation).unwrap());
    legacy.save_control(&hub, serde_json::from_str(r#"{"project":"r"}"#).unwrap()).await.unwrap();
    let alpha = rename("Alpha");
    let first = context(b"old", &alpha);
    let beta = rename("Beta");
    let second = context(b"new", &beta);
    let accepted = local_rename(&service, second.clone(), beta.clone()).await.unwrap();
    let waiting = hub.project_changes();
    assert_eq!(local_rename(&service, first, alpha).await, Err(Error::Unavailable));
    let json = ProjectRename { name: beta.name.clone(), ..old };
    let refused = hub.rename_for_record(&service.access, Some(&"new".into()), json).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(local_rename(&service, second, beta).await.unwrap(), accepted);
    assert!(!waiting.has_changed().unwrap());
}

#[derive(Default)]
struct Pause {
    started: Notify,
    resume: Notify,
}

struct Streams {
    server: Server,
    pause: Option<Arc<Pause>>,
}

impl Transport for Streams {
    fn peer(&self) -> Vec<u8> {
        vec![1]
    }

    fn open(&self) -> rrpc::Task<'_, Pipe> {
        Box::pin(async {
            let (client, hub) = duplex(128);
            let (read, write) = split(hub);
            let server = self.server.clone();
            tokio::spawn(async move {
                let _ = server.serve(Pipe::new(write, read)).await;
            });
            let (mut read, write) = split(client);
            let Some(pause) = self.pause.clone() else { return Ok(Pipe::new(write, read)) };
            let (mut forward, reader) = duplex(128);
            tokio::spawn(async move {
                let mut first = [0; 100];
                read.read_exact(&mut first).await.unwrap();
                forward.write_all(&first).await.unwrap();
                pause.started.notify_one();
                pause.resume.notified().await;
                let _ = tokio::io::copy(&mut read, &mut forward).await;
            });
            Ok(Pipe::new(write, reader))
        })
    }
}

fn client(service: Service, pause: Option<Arc<Pause>>) -> ProjectsClient {
    let limits = service.limits;
    let server = Server::new(ClientToHub::server(service), limits);
    ProjectsClient::new(ClientToHub::client(Session::new(Streams { server, pause }, limits)))
}

#[tokio::test]
async fn the_page_in_flight_keeps_its_old_name_and_one_edit_reorders_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (handler, _client) = service(&hub);
    let initial = "z".repeat(500);
    let _ = hub.apply_rename(handler.access.clone(), rename(&initial), None).await.unwrap();
    hub.store().add_project(&"another".into(), &"rep".into(), "Beta", "/another", 0).unwrap();
    let pause = Arc::new(Pause::default());
    let reader = client(handler, Some(pause.clone()));
    let (writing, _writer) = service(&hub);
    let writer = client(writing, None);
    let opening = tokio::spawn(reader.summaries().watch());
    tokio::time::timeout(WAIT, pause.started.notified()).await.unwrap();
    let reply = writer.rename(rename("Alpha")).with_reply().await.unwrap();
    let latest = writer.summaries().at_least(reply.revision.unwrap()).snapshot().await.unwrap();
    assert_eq!(latest.projects[0].name, "Alpha");
    assert_eq!(latest.projects[1].name, "Beta");
    pause.resume.notify_one();
    let mut watch = opening.await.unwrap().unwrap();
    assert_eq!(watch.initial.projects[1].name, initial);
    let update = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap();
    let Update::Value(edit) = update else { panic!() };
    assert_eq!(edit.first, protocol::client::projects::Edit::Replace(latest.projects[0].clone()));
    assert!(edit.rest.is_empty());
    assert_eq!(watch.through(), latest.through.get());
}

#[tokio::test]
async fn a_large_update_relists_or_stops_without_claiming_unapplied_progress() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (handler, _client) = service(&hub);
    let access = handler.access.clone();
    let api = client(handler, None);
    let mut watch = api.summaries().watch().await.unwrap();
    let large = rename(&"A".repeat(512));
    assert_eq!(api.rename(large.clone()).await, Err(Error::TooLarge));
    assert_eq!(api.summaries().snapshot().await.unwrap(), watch.initial);
    let _ = hub.apply_rename(access.clone(), large, None).await.unwrap();
    let update = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap();
    let Update::Replace(list) = update else { panic!() };
    assert_eq!(list.projects[0].name.len(), 512);
    let applied = watch.through();
    let _ = hub.apply_rename(access, rename(&"B".repeat(1024)), None).await.unwrap();
    assert!(matches!(tokio::time::timeout(WAIT, watch.next()).await.unwrap(), Err(Error::TooLarge)));
    assert_eq!(watch.through(), applied);
    assert_eq!(api.summaries().snapshot().await, Err(Error::TooLarge));
}

#[tokio::test]
async fn repository_selections_keep_the_original_project_across_pages_and_fail_without_the_last_page() {
    use protocol::client::repositories::RepositoriesClient;
    use protocol::client::v7::ClientToHub as Seven;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (handler, _client) = service(&hub);
    let limits = handler.limits;
    let path = "a".repeat(limits.frame_bytes + 1);
    let old = hub.store().add_project(&"old".into(), &"first".into(), "Site", &path, 0).unwrap();
    let before = hub.store().current_rev().unwrap();
    let pause = Arc::new(Pause::default());
    let server = Server::new(Seven::server(handler), limits);
    let streams = Streams { server, pause: Some(pause.clone()) };
    let reader = RepositoriesClient::new(Seven::client(Session::new(streams, limits)));

    let opening = tokio::spawn(reader.selections().snapshot());
    tokio::time::timeout(WAIT, pause.started.notified()).await.unwrap();
    hub.store().set_archived(&old.id, old.rev, true).unwrap();
    let new = hub.store().add_project(&"new".into(), &"second".into(), "Site", &"b".repeat(300), 0).unwrap();
    pause.resume.notify_one();
    let held = opening.await.unwrap().unwrap();
    assert_eq!(held.through, before);
    assert_eq!(held.projects[0].id, old.id);
    assert_eq!(held.projects[0].first.origin.checkout(), Some(path.as_str()));
    pause.resume.notify_one();
    let fresh = reader.selections().snapshot().await.unwrap();
    assert_eq!(fresh.projects[0].id, new.id);
    assert_eq!(fresh.projects[0].first.id.as_str(), "second");
    pause.started.notified().await;

    let pending = tokio::spawn(reader.selections().snapshot());
    tokio::time::timeout(WAIT, pause.started.notified()).await.unwrap();
    tokio::time::pause();
    tokio::time::advance(protocol::client_to_hub::INITIAL_READ).await;
    assert_eq!(pending.await.unwrap(), Err(Error::Timeout));
    pause.resume.notify_one();
}
