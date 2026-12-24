use std::sync::Arc;
use std::time::Duration;

use protocol::provider::inventory::{INVENTORY_READ_TIMEOUT, InstancesClient, Inventory};
use protocol::provider::machines::{Binding, GithubCredentials, MachinesClient, OPEN_TIMEOUT, OpenOutcome};
use protocol::provider::v2::{HubToProvider, ProviderV2};
use rrpc::{Error, Side, Update};
use rrpc_runtime::{Connection, Limits, Session};
use tokio::io::{duplex, split};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{advance, timeout};

use super::serve_v2;
use super::tests::Fake;
use crate::{Instance, InstanceState, WorkerEnvironment, WorkerMachines};

type Scans = mpsc::UnboundedReceiver<oneshot::Sender<Vec<Instance>>>;

struct Child {
    connection: Connection<ProviderV2>,
    session: Session,
    machines: MachinesClient,
    instances: InstancesClient,
    bindings: mpsc::UnboundedReceiver<Binding>,
    serving: tokio::task::JoinHandle<rrpc::Result<()>>,
}

async fn connected(provider: Fake) -> Child {
    let (parent, child) = duplex(256);
    let (reader, writer) = split(child);
    let provider = Arc::new(provider);
    let (made, bindings) = mpsc::unbounded_channel();
    let serving = tokio::spawn(serve_v2(
        move |binding| {
            made.send(binding.clone()).unwrap();
            Ok(provider.clone())
        },
        "provider-build",
        reader,
        writer,
    ));
    let (reader, writer) = split(parent);
    let pipes = rrpc_stdio::negotiate_profile::<ProviderV2>(
        reader,
        writer,
        Side::Initiator,
        b"provider".to_vec(),
        Limits::default(),
    )
    .await
    .unwrap();
    let connection = Connection::<ProviderV2>::builder(pipes).start().unwrap();
    let mut session = Session::new(HubToProvider::spec());
    session.authenticated(connection.channel()).unwrap();
    Child {
        connection,
        machines: MachinesClient::new(session.client()),
        instances: InstancesClient::new(session.client()),
        session,
        bindings,
        serving,
    }
}

fn binding() -> Binding {
    Binding { hub: "first".into(), worker_build: "hub-build".into() }
}

async fn bound() -> (Child, Scans) {
    let (scans, rx) = mpsc::unbounded_channel();
    let child = connected(Fake { scans: Some(scans), ..Fake::default() }).await;
    assert!(matches!(child.machines.open(binding()).await.unwrap(), OpenOutcome::Opened(_)));
    (child, rx)
}

fn machine(id: &str) -> Instance {
    Instance { instance_id: id.into(), state: InstanceState::Stopped, base_image: false, epoch: None }
}

#[tokio::test]
async fn opening_machines_binds_once_to_the_hub_and_the_build_its_workers_must_run() {
    let Child { connection, session, machines, instances, mut bindings, serving } = connected(Fake::default()).await;
    assert_eq!(instances.inventory().snapshot().await, Err(Error::Unauthorized));
    let binding = binding();
    for invalid in
        [Binding { hub: "".into(), ..binding.clone() }, Binding { worker_build: String::new(), ..binding.clone() }]
    {
        assert_eq!(machines.open(invalid).await, Err(Error::Malformed));
    }
    assert!(bindings.try_recv().is_err());

    assert!(matches!(instances.inventory().watch().await, Err(Error::Unauthorized)));
    let (first, repeat) =
        tokio::try_join!(machines.open(binding.clone()).into_future(), machines.open(binding.clone()).into_future())
            .unwrap();
    assert_eq!(first, repeat);
    let OpenOutcome::Opened(declared) = &first else { panic!() };
    assert_eq!(declared.provider, "fake");
    assert_eq!(declared.build, "provider-build");
    assert_eq!(declared.github, GithubCredentials::Machine);
    assert!(declared.base_images);
    assert_eq!(bindings.try_recv().unwrap(), binding);

    for changed in [
        Binding { hub: "second".into(), ..binding.clone() },
        Binding { worker_build: "different".into(), ..binding.clone() },
    ] {
        assert_eq!(machines.open(changed).await, Ok(OpenOutcome::AlreadyBound));
    }
    assert_eq!(machines.open(binding).await, Ok(first));
    assert!(bindings.try_recv().is_err());
    drop((session, connection));
    timeout(OPEN_TIMEOUT, serving).await.unwrap().unwrap().unwrap();
}

#[tokio::test]
async fn binding_a_child_without_a_valid_declaration_never_opens_its_inventory() {
    let environment = WorkerEnvironment { machines: WorkerMachines::Unknown, ..WorkerEnvironment::HUB_MACHINE };
    let child = connected(Fake { environment, ..Fake::default() }).await;

    assert_eq!(child.machines.open(binding()).await, Err(Error::Malformed));
    assert_eq!(child.instances.inventory().snapshot().await, Err(Error::Unauthorized));
}

#[tokio::test(start_paused = true)]
async fn a_slow_finite_read_registers_before_scanning_and_leaves_no_background_work() {
    let (child, mut scans) = bound().await;
    let read = tokio::spawn(child.instances.inventory().snapshot());
    let waiting = timeout(OPEN_TIMEOUT, scans.recv()).await.unwrap().unwrap();
    advance(OPEN_TIMEOUT + Duration::from_secs(1)).await;
    let rows = vec![machine("asleep"), Instance { base_image: true, ..machine("base") }];
    waiting.send(rows.clone()).unwrap();

    assert_eq!(read.await.unwrap(), Ok(Inventory::Snapshot(rows)));
    advance(INVENTORY_READ_TIMEOUT * 3).await;
    assert!(scans.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn a_stalled_follow_scan_turns_stale_then_recovers_and_dropping_the_watch_stops_the_scan() {
    let (child, mut scans) = bound().await;
    let open = tokio::spawn(child.instances.inventory().watch());
    let rows = vec![machine("here")];
    timeout(OPEN_TIMEOUT, scans.recv()).await.unwrap().unwrap().send(rows.clone()).unwrap();
    let mut watch = open.await.unwrap().unwrap();
    assert_eq!(watch.initial, Inventory::Snapshot(rows));

    let stalled = timeout(INVENTORY_READ_TIMEOUT * 2, scans.recv()).await.unwrap().unwrap();
    let change = timeout(INVENTORY_READ_TIMEOUT * 2, watch.next()).await.unwrap().unwrap();
    assert!(stalled.is_closed());
    assert!(matches!(change, Update::Value(Inventory::Unavailable)));

    timeout(INVENTORY_READ_TIMEOUT * 2, scans.recv()).await.unwrap().unwrap().send(vec![]).unwrap();
    assert!(matches!(watch.next().await.unwrap(), Update::Value(Inventory::Snapshot(rows)) if rows.is_empty()));
    let mut pending = timeout(INVENTORY_READ_TIMEOUT * 2, scans.recv()).await.unwrap().unwrap();
    drop(watch);
    timeout(OPEN_TIMEOUT, pending.closed()).await.unwrap();
    advance(INVENTORY_READ_TIMEOUT * 3).await;
    assert!(scans.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn a_rescan_during_paging_follows_the_original_snapshot_without_mixing_rows() {
    let (child, mut scans) = bound().await;
    let opening = tokio::spawn(child.instances.inventory().watch());
    let initial = timeout(OPEN_TIMEOUT, scans.recv()).await.unwrap().unwrap();
    let fresh = tokio::spawn(child.instances.inventory().snapshot());
    let rows = vec![machine("first"), machine(&"x".repeat(3 * Limits::default().page_bytes)), machine("z")];
    initial.send(rows.clone()).unwrap();
    let rescan = timeout(OPEN_TIMEOUT, scans.recv()).await.unwrap().unwrap();
    rescan.send(vec![machine("later")]).unwrap();
    assert_eq!(fresh.await.unwrap(), Ok(Inventory::Snapshot(vec![machine("later")])));
    assert!(!opening.is_finished());

    let mut watch = opening.await.unwrap().unwrap();
    assert_eq!(watch.initial, Inventory::Snapshot(rows));
    let before = watch.through();
    let update = timeout(OPEN_TIMEOUT, watch.next()).await.unwrap().unwrap();
    assert!(matches!(update, Update::Value(Inventory::Snapshot(rows)) if rows == [machine("later")]));
    assert!(watch.through() > before);
}

#[tokio::test(start_paused = true)]
async fn an_ambiguous_scan_invalidates_the_reading_for_existing_watchers_too() {
    let (child, mut scans) = bound().await;
    let opening = tokio::spawn(child.instances.inventory().watch());
    timeout(OPEN_TIMEOUT, scans.recv()).await.unwrap().unwrap().send(vec![machine("old")]).unwrap();
    let mut watch = opening.await.unwrap().unwrap();
    let check = tokio::spawn(child.instances.inventory().snapshot());
    let scan = timeout(OPEN_TIMEOUT, scans.recv()).await.unwrap().unwrap();
    let first = Instance { epoch: Some("one".into()), ..machine("new") };
    let second = Instance { epoch: Some("two".into()), ..machine("new") };
    scan.send(vec![first, second]).unwrap();

    assert_eq!(check.await.unwrap(), Ok(Inventory::Unavailable));
    let update = timeout(OPEN_TIMEOUT, watch.next()).await.unwrap().unwrap();
    assert!(matches!(update, Update::Value(Inventory::Unavailable)));
    assert_eq!(watch.initial, Inventory::Snapshot(vec![machine("old")]));
}
