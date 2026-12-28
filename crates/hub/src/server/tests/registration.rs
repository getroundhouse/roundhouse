use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Waker;
use std::time::{Duration, Instant};

use protocol::client::projects::ProjectsClient;
use protocol::client::v7::ClientToHub;
use rrpc::{Context, Error, Response, Router};
use rusqlite::functions::FunctionFlags;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::Notify;

use super::{WAIT, revocable_service};
use crate::hub::Hub;
use crate::hub::tests::hub_in;
use crate::store::tests::hold_reader;

fn opening<'a>(router: &'a Router, name: &'static str) -> impl Future<Output = rrpc::Result<Response>> + 'a {
    let method = ClientToHub::spec().method(name).unwrap();
    let input = rrpc::encode(()).unwrap();
    let cx = Context::incoming(method, Instant::now() + WAIT, None, true).unwrap();
    router.dispatch(name, cx, input)
}

// A fence on the only blocking thread drains all earlier submissions before counting the SQL they ran.
fn serial() -> Runtime {
    Builder::new_current_thread().enable_all().max_blocking_threads(1).build().unwrap()
}

fn count_reads(hub: &Hub) -> Arc<AtomicUsize> {
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    let reader = hold_reader(hub.store());
    reader
        .create_scalar_function("counted", 1, FunctionFlags::SQLITE_INNOCUOUS, move |cx| {
            count.fetch_add(1, Ordering::Relaxed);
            cx.get::<i64>(0)
        })
        .unwrap();
    reader
        .execute_batch(
            "CREATE TEMP VIEW counters AS SELECT name, counted(value) AS value FROM main.counters;
             CREATE TEMP VIEW hub_settings AS SELECT * FROM main.hub_settings WHERE counted(1);",
        )
        .unwrap();
    reads
}

#[test]
fn cancelled_list_registrations_never_start_sql_when_the_reader_becomes_free() {
    serial().block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (service, _registration) = revocable_service(hub.clone(), &client);
        let router = ClientToHub::server(service);
        let reads = count_reads(&hub);
        let mut observed = Vec::new();

        let lists = [
            ("Projects.summaries", 1),
            ("Providers.configurations", 1),
            ("HubSwitches.current", 1),
            ("Sidebar.current", 1),
            // The revision and a setting, in one transaction.
            ("AgentCatalog.current", 2),
            ("AccountLimits.heard", 1),
        ];
        for (name, counted) in lists {
            {
                let _held = hold_reader(hub.store());
                let mut call = std::pin::pin!(opening(&router, name));
                assert!(call.as_mut().poll(&mut std::task::Context::from_waker(Waker::noop())).is_pending());
                assert_eq!(hub.status().requests, 1);
            }
            assert_eq!(hub.status().requests, 0);
            tokio::task::spawn_blocking(|| ()).await.unwrap();
            observed.push((name, reads.swap(0, Ordering::Relaxed)));
            assert!(matches!(opening(&router, name).await.unwrap(), Response::Feed { next: Some(_), .. }));
            assert_eq!(reads.swap(0, Ordering::Relaxed), counted, "{name}");
        }

        assert!(observed.iter().all(|(_, n)| *n == 0), "{observed:?}");
    });
}

#[test]
fn a_timed_out_project_snapshot_leaves_only_the_next_snapshot_to_read() {
    let runtime = serial();
    let dir = tempfile::tempdir().unwrap();
    let hub = runtime.block_on(async { hub_in(dir.path()) });
    let reads = count_reads(&hub);
    let client = ProjectsClient::new(hub.seven_for_test("phone", runtime.handle().clone()));

    {
        let _held = hold_reader(hub.store());
        runtime.block_on(async {
            let snapshot = tokio::spawn(client.summaries().snapshot());
            waiting::task::until(WAIT, "registration did not start", || hub.status().requests == 1).await;
            expire(ClientToHub::spec().open_timeout).await;
            assert_eq!(snapshot.await.unwrap(), Err(Error::Timeout));
            waiting::task::until(WAIT, "registration still active", || hub.status().requests == 0).await;
        });
    }

    runtime.block_on(async { tokio::task::spawn_blocking(|| ()).await.unwrap() });
    let late = reads.swap(0, Ordering::Relaxed);
    let snapshot = runtime.block_on(client.summaries().snapshot()).unwrap();
    assert_eq!(snapshot.projects[0].name, "repo");
    assert_eq!(reads.load(Ordering::Relaxed), 1);
    assert_eq!(late, 0);
}

#[tokio::test]
async fn a_watch_losing_its_registration_during_a_refresh_cannot_return_the_result() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, registration) = revocable_service(hub.clone(), &client);
    let router = ClientToHub::server(service);
    let Response::Feed { next: Some(mut source), .. } = opening(&router, "Projects.summaries").await.unwrap() else {
        panic!()
    };
    hub.store().add_project(&"another".into(), &"rep".into(), "Beta", "/another", 0).unwrap();
    let mut refresh = source.next();
    {
        let _held = hold_reader(hub.store());
        assert!(refresh.as_mut().poll(&mut std::task::Context::from_waker(Waker::noop())).is_pending());
        drop(registration);
    }
    assert_eq!(tokio::time::timeout(WAIT, refresh).await.unwrap().err(), Some(Error::Unavailable));
}

#[tokio::test]
async fn dropping_an_active_list_read_stops_before_the_next_row() {
    let accounts = cancelled_after_first_row("AgentCatalog.current", "accounts", "rev").await;
    let projects = cancelled_after_first_row("Projects.summaries", "projects", "name").await;
    assert_eq!((accounts, projects), (1, 1));
}

async fn cancelled_after_first_row(name: &'static str, table: &str, column: &str) -> usize {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _registration) = revocable_service(hub.clone(), &client);
    let router = ClientToHub::server(service);
    for id in ["one", "two", "three"] {
        hub.store().account_made(&id.into()).unwrap();
    }
    for id in ["one", "two"] {
        hub.store().add_project(&id.into(), &id.into(), id, &format!("/{id}"), 0).unwrap();
    }
    let FirstRow { entered, seen, release } = pause_first_row(&hub, table, column);
    tokio::select! {
        result = opening(&router, name) => panic!("{name} returned early: {:?}", result.err()),
        result = tokio::time::timeout(WAIT, entered.notified()) => result.unwrap(),
    }
    release.send(Ok(())).unwrap();
    let visited = {
        let _done = hold_reader(hub.store());
        seen.load(Ordering::Relaxed)
    };
    opening(&router, name).await.unwrap();
    assert_eq!(seen.load(Ordering::Relaxed) - visited, 3);
    visited
}

struct FirstRow {
    entered: Arc<Notify>,
    seen: Arc<AtomicUsize>,
    release: std::sync::mpsc::Sender<rusqlite::Result<()>>,
}

fn pause_first_row(hub: &Hub, table: &str, column: &str) -> FirstRow {
    let entered = Arc::new(Notify::new());
    let first = entered.clone();
    let seen = Arc::new(AtomicUsize::new(0));
    let count = seen.clone();
    let (release, resume) = std::sync::mpsc::channel();
    {
        let reader = hold_reader(hub.store());
        reader
            .create_scalar_function("visited", 1, FunctionFlags::SQLITE_INNOCUOUS, move |cx| {
                if count.fetch_add(1, Ordering::Relaxed) == 0 {
                    first.notify_one();
                    resume.recv_timeout(WAIT).unwrap()?;
                }
                cx.get::<rusqlite::types::Value>(0)
            })
            .unwrap();
        reader
            .execute_batch(&format!(
                "CREATE TEMP VIEW {table} AS SELECT rowid, visited({column}) AS {column}, * FROM main.{table};"
            ))
            .unwrap();
    }

    FirstRow { entered, seen, release }
}

async fn expire(limit: Duration) {
    tokio::time::pause();
    tokio::time::advance(limit + Duration::from_millis(1)).await;
    tokio::time::resume();
}

#[tokio::test]
async fn a_slow_refresh_gets_one_bounded_relist_and_a_failed_read_gets_none() {
    enum Case {
        Released,
        Held,
        Failed,
    }
    for case in [Case::Released, Case::Held, Case::Failed] {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = ProjectsClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
        let mut watch = client.summaries().watch().await.unwrap();
        let through = watch.through();
        let row = pause_first_row(&hub, "projects", "name");
        hub.store().add_project(&"another".into(), &"rep".into(), "Beta", "/another", 0).unwrap();
        tokio::time::timeout(WAIT, row.entered.notified()).await.unwrap();

        if matches!(case, Case::Failed) {
            row.release.send(Err(rusqlite::Error::InvalidQuery)).unwrap();
            assert_eq!(tokio::time::timeout(WAIT, watch.next()).await.unwrap().err(), Some(Error::Internal));
        } else {
            expire(ClientToHub::spec().read_timeout).await;
            waiting::task::until(WAIT, "watch still fresh", || !watch.ready()).await;
            if matches!(case, Case::Released) {
                row.release.send(Ok(())).unwrap();
                let update = tokio::time::timeout(WAIT, watch.next()).await.unwrap().unwrap();
                let rrpc::Update::Replace(list) = update else { panic!() };
                assert!(watch.ready() && watch.through() > through);
                assert_eq!(list.projects[0].name, "Beta");
                assert_eq!(row.seen.load(Ordering::Relaxed), 3);
                continue;
            }
            waiting::task::until(WAIT, "relist did not start", || hub.status().requests == 1).await;
            expire(ClientToHub::spec().open_timeout).await;
            assert_eq!(tokio::time::timeout(WAIT, watch.next()).await.unwrap().err(), Some(Error::Timeout));
            row.release.send(Ok(())).unwrap();
        }
        assert_eq!(watch.through(), through);
        assert_eq!(watch.next().await.err(), Some(Error::Disconnected));
        assert_eq!(row.seen.load(Ordering::Relaxed), 1);
    }
}
