use std::fs;
use std::sync::Arc;

use protocol::client::ErrorCode;
use protocol::model::ProviderDeclaration;
use protocol::provider::inventory::{INVENTORY_READ_TIMEOUT, Instances, Inventory};
use protocol::provider::machines::{Binding, Declaration, Machines, OPEN_TIMEOUT, OpenOutcome};
use protocol::provider::v2::{HubToProvider, ProviderV2};
use providers::{Provider, ProviderError};
use rrpc::{Change, Context, Error, Feed, HandlerResult, Side, Update};
use rrpc_runtime::{Connection, Limits};
use tokio::io::AsyncReadExt;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, timeout};

use super::opening::{Protocol, in_memory};
use super::tests::linked;
use super::{Open, PROGRAM_GRACE, ProbeError, ProgramProvider};

fn recording(dir: &std::path::Path) -> Open {
    let (_, pending) = tokio::io::duplex(1);
    super::v2_tests::recording(dir, pending)
}

fn deadline() -> std::time::Instant {
    (Instant::now() + INVENTORY_READ_TIMEOUT).into_std()
}

#[tokio::test]
async fn a_childs_watch_distinguishes_recreation_failure_and_an_empty_scan_and_goes_stale_on_disconnect() {
    let dir = tempfile::tempdir().unwrap();
    let provider = linked("elsewhere", INVENTORY_READ_TIMEOUT, recording(dir.path()));
    let instances = dir.path().join("instances");
    let machine = instances.join("first");
    fs::create_dir_all(&machine).unwrap();
    fs::write(machine.join("epoch"), "local:42").unwrap();
    let child = provider.connection().await.unwrap();
    let mut watch = child.inventory().unwrap().watch().await.unwrap();
    let Inventory::Snapshot(rows) = &watch.initial else { panic!() };
    assert_eq!(rows[0].instance_id.as_str(), "first");
    assert_eq!(rows[0].epoch, Some("local:42".into()));
    let first = watch.through();

    // Recreate between scans, keeping both the name and the reported state.
    fs::rename(&machine, dir.path().join("retired")).unwrap();
    fs::create_dir(&machine).unwrap();
    fs::write(machine.join("epoch"), "local:87").unwrap();
    let replacement = child.inventory().unwrap().snapshot().await.unwrap();
    let expected = providers::Instance { epoch: Some("local:87".into()), ..rows[0].clone() };
    assert_eq!(replacement, Inventory::Snapshot(vec![expected]));
    let change = timeout(INVENTORY_READ_TIMEOUT, watch.next()).await.unwrap().unwrap();
    assert!(matches!(change, Update::Value(value) if value == replacement));
    assert!(watch.through() > first);
    let second = watch.through();

    fs::remove_file(machine.join("epoch")).unwrap();
    fs::remove_dir(&machine).unwrap();
    fs::remove_dir(&instances).unwrap();
    fs::write(&instances, b"not a directory").unwrap();
    let Err(ProbeError::Inventory(ProviderError::Answered(error))) = provider.probe(deadline()).await else {
        panic!("failed scan must be an explicit inventory failure");
    };
    assert_eq!(error.code, ErrorCode::Unavailable);
    let change = timeout(INVENTORY_READ_TIMEOUT, watch.next()).await.unwrap().unwrap();
    assert!(matches!(change, Update::Value(Inventory::Unavailable)));
    assert!(watch.through() > second);
    assert!(watch.ready());
    assert!(matches!(&watch.initial, Inventory::Snapshot(rows) if rows[0].instance_id.as_str() == "first"));

    fs::remove_file(&instances).unwrap();
    fs::create_dir(&instances).unwrap();
    provider.probe(deadline()).await.unwrap();
    let change = timeout(INVENTORY_READ_TIMEOUT, watch.next()).await.unwrap().unwrap();
    assert!(matches!(change, Update::Value(Inventory::Snapshot(rows)) if rows.is_empty()));
    fs::create_dir(instances.join("restored")).unwrap();
    provider.probe(deadline()).await.unwrap();
    let change = timeout(INVENTORY_READ_TIMEOUT, watch.next()).await.unwrap().unwrap();
    let Update::Value(Inventory::Snapshot(last)) = change else { panic!() };
    assert!(watch.ready());
    assert!(Arc::ptr_eq(&child, &provider.connection().await.unwrap()));
    assert!(matches!(provider.list().await, Err(ProviderError::Unsupported(_))));
    provider.shut_down(PROGRAM_GRACE).await;
    assert!(!watch.ready());
    assert!(matches!(watch.next().await, Err(Error::Disconnected)));
    assert_eq!(last[0].instance_id.as_str(), "restored");
    assert_eq!(last[0].epoch, None);
}

/// Stop forwarding in the second 64 KiB page. Leave stdout open until the second child is ready,
/// so only the process exit can fail the old read.
fn interrupt_once(open: Open) -> (Open, oneshot::Receiver<tokio::io::DuplexStream>) {
    let (send, stalled) = oneshot::channel();
    let first = parking_lot::Mutex::new(Some(send));
    let open = Arc::new(open);
    let open = Open::new(open.protocol, move |deadline| {
        let send = first.lock().take();
        let open = open.clone();
        Box::pin(async move {
            let mut child = open.start(deadline).await?;
            if let Some(send) = send {
                let (reader, mut writer) = tokio::io::duplex(4096);
                let mut input = child.reader.take(96 << 10);
                tokio::spawn(async move {
                    let n = tokio::io::copy(&mut input, &mut writer).await.unwrap();
                    assert_eq!(n, 96 << 10);
                    send.send(writer).unwrap();
                    // Keep the pipe to the child open until it exits.
                    let _ = tokio::io::copy(&mut input.into_inner(), &mut tokio::io::sink()).await;
                });
                child.reader = Box::new(reader);
            }
            Ok(child)
        })
    });
    (open, stalled)
}

#[tokio::test]
async fn a_probe_interrupted_between_pages_never_finishes_on_a_replacement_child() {
    let dir = tempfile::tempdir().unwrap();
    let instances = dir.path().join("instances");
    fs::create_dir(&instances).unwrap();
    for i in 0..1024 {
        fs::create_dir(instances.join(format!("{i:0112}"))).unwrap();
    }
    fs::write(instances.join(format!("{:0112}", 0)).join("epoch"), "local:42").unwrap();
    let (open, stalled) = interrupt_once(recording(dir.path()));
    let provider = Arc::new(linked("elsewhere", INVENTORY_READ_TIMEOUT, open));
    let caller = provider.clone();
    let probe = tokio::spawn(async move { caller.probe(deadline()).await });
    let held = timeout(INVENTORY_READ_TIMEOUT, stalled).await.unwrap().unwrap();
    assert!(!probe.is_finished());
    let binding = fs::read_to_string(dir.path().join("made.binding")).unwrap();
    let (pid, _) = binding.split_once(' ').unwrap();
    fs::rename(&instances, dir.path().join("previous")).unwrap();
    fs::create_dir_all(instances.join("other")).unwrap();
    process::signal_group(pid.parse().unwrap(), process::Signal::Kill);

    let answer = timeout(INVENTORY_READ_TIMEOUT, probe).await.unwrap().unwrap();
    assert!(matches!(answer, Err(ProbeError::Inventory(_))), "{answer:?}");
    assert_eq!(fs::read_to_string(dir.path().join("made.binding")).unwrap(), binding);
    let replacement = provider.connection().await.unwrap();
    drop(held);
    let inventory = replacement.inventory().unwrap().snapshot().await.unwrap();
    let Inventory::Snapshot(rows) = inventory else { panic!() };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].instance_id.as_str(), "other");
    provider.shut_down(PROGRAM_GRACE).await;
}

#[tokio::test]
async fn a_typed_check_neither_starts_nor_contacts_a_provider_one_program() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use protocol::client::machines::{ChangeProvider, ProviderChange};
    use protocol::client::providers::ProvidersClient;
    use protocol::provider::{ProviderOutcome, ProviderResponse};

    let dir = tempfile::tempdir().unwrap();
    let opens = Arc::new(AtomicUsize::new(0));
    let requests = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let heard = requests.clone();
    let open = super::tests::opening(opens.clone(), move |_, stream| {
        let list = ProviderResponse::Instances(protocol::provider::Instances { instances: vec![] });
        let replies = vec![Some(super::tests::hello_of_machines(vec![])), Some(ProviderOutcome::Response(list)), None];
        super::tests::scripted(stream, replies, heard.clone())
    });
    let provider = Arc::new(linked("elsewhere", INVENTORY_READ_TIMEOUT, open));
    let hub = Arc::new(crate::hub::tests::hub_with_provider(dir.path(), provider));
    let client = ProvidersClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let check = || client.test("elsewhere".into());

    assert_eq!(check().await, Err(Error::Unsupported));
    assert_eq!(opens.load(Ordering::SeqCst), 0);
    let legacy = ChangeProvider { name: "elsewhere".into(), expected: None, change: ProviderChange::Test };
    hub.change_provider(legacy).await.unwrap();
    assert_eq!(check().await, Err(Error::Unsupported));
    hub.shut_down_providers().await;

    assert_eq!(opens.load(Ordering::SeqCst), 1);
    let asked = requests.lock();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0]["method"], "hello");
    assert_eq!(asked[1]["method"], "list");
}

struct Registration {
    context: Context,
    answer: oneshot::Sender<Feed<Inventory, Inventory>>,
}

struct Scripted(mpsc::UnboundedSender<Registration>);

impl Machines for Scripted {
    async fn open(&self, cx: Context, _: Binding) -> HandlerResult<OpenOutcome> {
        tokio::time::advance(OPEN_TIMEOUT / 2).await;
        let machines = ProviderDeclaration {
            info: None,
            capabilities: providers::Capabilities::default(),
            environment: providers::WorkerEnvironment::default(),
        };
        cx.reply(OpenOutcome::Opened(Declaration::new("test".into(), "build".into(), machines)))
    }
}

impl Instances for Scripted {
    async fn inventory(&self, context: Context) -> rrpc::Result<Feed<Inventory, Inventory>> {
        let (answer, result) = oneshot::channel();
        self.0.send(Registration { context, answer }).map_err(|_| Error::Disconnected)?;
        result.await.map_err(|_| Error::Disconnected)
    }
}

fn scripted() -> (Arc<ProgramProvider>, mpsc::UnboundedReceiver<Registration>) {
    let (requests, incoming) = mpsc::unbounded_channel();
    let open = in_memory(Protocol::Two, Arc::default(), move |_, stream| {
        let server = HubToProvider::server(Scripted(requests.clone()));
        async move {
            let (reader, writer) = tokio::io::split(stream);
            let limits = Limits { frame_bytes: 512, page_bytes: 128, ..Limits::default() };
            let pipes = rrpc_stdio::negotiate_profile::<ProviderV2>(
                reader,
                writer,
                Side::Responder,
                b"parent".to_vec(),
                limits,
            )
            .await
            .unwrap();
            let rpc = Connection::<ProviderV2>::builder(pipes).serve(server).with_limits(limits).start().unwrap();
            rpc.closed().await;
        }
    });
    (Arc::new(linked("elsewhere", OPEN_TIMEOUT, open)), incoming)
}

fn snapshot(id: &str) -> Inventory {
    Inventory::Snapshot(vec![providers::Instance {
        instance_id: id.into(),
        state: providers::InstanceState::Stopped,
        base_image: false,
        epoch: None,
    }])
}

#[tokio::test(start_paused = true)]
async fn the_probe_shares_its_deadline_with_open_and_distinguishes_registration_timeout_from_malformed_rows() {
    let (provider, mut incoming) = scripted();
    let start = Instant::now();
    let end = start + OPEN_TIMEOUT;
    let caller = provider.clone();
    let probe = tokio::spawn(async move { caller.probe(end.into_std()).await });
    let first = timeout(OPEN_TIMEOUT, incoming.recv()).await.unwrap().unwrap();
    assert!(!first.context.watching());
    assert_eq!(first.context.deadline(), end.into_std());
    assert!(matches!(probe.await.unwrap(), Err(ProbeError::Timeout)));
    assert_eq!(Instant::now(), end);
    assert!(first.answer.is_closed());

    let caller = provider.clone();
    let probe = tokio::spawn(async move { caller.probe(deadline()).await });
    let second = timeout(OPEN_TIMEOUT, incoming.recv()).await.unwrap().unwrap();
    assert!(matches!(probe.await.unwrap(), Err(ProbeError::Timeout)));
    assert_eq!(Instant::now(), end + OPEN_TIMEOUT);
    assert!(second.answer.is_closed());

    let Inventory::Snapshot(mut rows) = snapshot("here") else { panic!() };
    rows[0].epoch = Some("".into());
    for malformed in [snapshot(".."), Inventory::Snapshot(rows)] {
        let caller = provider.clone();
        let probe = tokio::spawn(async move { caller.probe(deadline()).await });
        let read = timeout(OPEN_TIMEOUT, incoming.recv()).await.unwrap().unwrap();
        assert!(read.answer.send(Feed::new(malformed, 4)).is_ok());
        assert!(matches!(probe.await.unwrap(), Err(ProbeError::Inventory(_))));
    }
    provider.shut_down(PROGRAM_GRACE).await;
}

#[tokio::test(start_paused = true)]
async fn an_oversized_change_relists_on_the_bound_child_and_keeps_the_last_reading_stale_until_complete() {
    let (provider, mut incoming) = scripted();
    let connection = provider.connection().await.unwrap();
    let open = tokio::spawn(connection.inventory().unwrap().watch());
    let first = timeout(OPEN_TIMEOUT, incoming.recv()).await.unwrap().unwrap();
    assert!(first.context.watching());
    assert_eq!(first.context.minimum(), None);
    let large = snapshot(&"large".repeat(512));
    let next = large.clone();
    let feed = Feed::new(snapshot("here"), 7).follow(move || {
        let value = next.clone();
        async move { Ok(Change::Value { value, through: 8 }) }
    });
    assert!(first.answer.send(feed).is_ok());
    let mut watch = open.await.unwrap().unwrap();
    let recovery = timeout(OPEN_TIMEOUT, incoming.recv()).await.unwrap().unwrap();
    assert_eq!(recovery.context.minimum(), Some(7));
    assert!(!watch.ready());
    assert_eq!(watch.initial, snapshot("here"));

    let (publish, ready) = oneshot::channel();
    let replacement = Feed::deferred(async move { Ok((ready.await.unwrap(), 8)) });
    assert!(recovery.answer.send(replacement).is_ok());
    tokio::time::advance(OPEN_TIMEOUT / 2).await;
    assert!(!watch.ready());
    publish.send(large.clone()).unwrap();
    assert!(matches!(watch.next().await.unwrap(), Update::Replace(value) if value == large));
    assert_eq!(watch.through(), 8);
    assert!(watch.ready());
    assert!(Arc::ptr_eq(&connection, &provider.connection().await.unwrap()));
    provider.shut_down(PROGRAM_GRACE).await;
}

#[tokio::test(start_paused = true)]
async fn a_check_that_waited_out_its_budget_for_the_connection_does_not_launch() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let launches = Arc::new(AtomicUsize::new(0));
    let open = in_memory(Protocol::Two, launches.clone(), |_, _| std::future::ready(()));
    let provider = linked("busy", OPEN_TIMEOUT, open);
    let held = provider.connection.lock().await;
    let mut check = std::pin::pin!(provider.probe(deadline()));
    tokio::select! {
        biased;
        early = &mut check => panic!("did not wait for the connection: {early:?}"),
        () = std::future::ready(()) => {}
    }
    tokio::time::advance(INVENTORY_READ_TIMEOUT).await;
    drop(held);
    assert!(matches!(check.await, Err(ProbeError::Timeout)));
    assert_eq!(launches.load(Ordering::SeqCst), 0);
}
