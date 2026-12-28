//! Exercise the reverse client and cut connections at specific points in admission and shutdown.

#![cfg(test)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use hub::{Hub, WorkerLinkV7};
use hub_endpoint::HubEndpoint;
use protocol::Build;
use protocol::dialing::{Admission, Ticket};
use protocol::model::{InstanceId, ProviderName, RunId, SessionStatus};
use protocol::worker::computer::Permission;
use protocol::worker::connection::StopOutcome;
use test_hub::TestHub;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use worker::{ComputerHelper, Config, HubLinkV7, TestToolsV7, Timers, WorkerToolsV7};
use worker_endpoint::{DialError, WorkerEndpoint};

pub(super) const WITHIN: Duration = waiting::LIMIT;
pub(super) const BUILD: Build = Build::from_stamp(Some("test-worker"), Some("123"));

pub(super) fn within(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async { timeout(WITHIN, test).await.unwrap() });
}

pub(super) async fn listen(dir: &Path) -> HubEndpoint {
    HubEndpoint::bind_worker_v7(&dir.join("hub.key")).await.unwrap()
}

pub(super) async fn ticket(hub: &Hub, listener: &HubEndpoint, instance: &InstanceId) -> Ticket {
    hub.worker_ticket_v7(instance, listener.address().await.unwrap()).await.unwrap().read().unwrap()
}

pub(super) async fn accept(hub: &Arc<Hub>, listener: &HubEndpoint) -> Option<WorkerLinkV7> {
    let wire = listener.accept().await.unwrap().await.unwrap();
    hub.admit_worker_v7(wire).await.unwrap()
}

async fn endpoint(ticket: &Ticket) -> WorkerEndpoint {
    WorkerEndpoint::bind(&ticket.hub, None, None, Timers::FOR_TESTS.hub_silent_within).await.unwrap()
}

pub(super) struct Running {
    pub(super) tools: TestToolsV7,
    pub(super) connected: watch::Receiver<Option<HubLinkV7>>,
    pub(super) task: JoinHandle<std::io::Result<()>>,
    pub(super) endpoint: Arc<WorkerEndpoint>,
}

pub(super) async fn start(given: Ticket, dir: &Path, build: Build) -> Running {
    let helper = env!("CARGO_BIN_FILE_COMPUTER_HELPER_STANDIN_computer_helper_standin");
    start_with_helper(given, dir, build, process::Program::new(helper, ["ready"])).await
}

pub(super) async fn start_with_helper(given: Ticket, dir: &Path, build: Build, helper: process::Program) -> Running {
    start_with(given, dir, build, helper, process::testing::git_environment().given()).await
}

pub(super) async fn start_with_env(given: Ticket, dir: &Path, build: Build, machine: process::Environment) -> Running {
    let helper = env!("CARGO_BIN_FILE_COMPUTER_HELPER_STANDIN_computer_helper_standin");
    start_with(given, dir, build, process::Program::new(helper, ["ready"]), machine).await
}

async fn start_with(
    given: Ticket,
    dir: &Path,
    build: Build,
    helper: process::Program,
    machine: process::Environment,
) -> Running {
    let endpoint = Arc::new(endpoint(&given).await);
    let worker = endpoint.clone();
    let config = Config { build, computer_helper: ComputerHelper(helper), ..Config::for_test(dir, machine) };
    let owner = WorkerToolsV7::new(config);
    let tools = owner.tools_for_test();
    let connected = owner.subscribe();
    let claim = worker::claim_instance(&dir.join("state")).unwrap();
    let task = tokio::spawn(async move {
        let dial = || async { worker.dial_admitted_v7(&given.secret).await.map_err(Into::into) };
        worker::serve_dialing_v7(dial, &claim, owner, WITHIN, std::future::pending()).await
    });
    Running { tools, connected, task, endpoint }
}

pub(super) async fn next(connected: &mut watch::Receiver<Option<HubLinkV7>>) -> HubLinkV7 {
    loop {
        connected.changed().await.unwrap();
        if let Some(client) = connected.borrow_and_update().clone() {
            return client;
        }
    }
}

#[test]
fn a_live_run_needs_fresh_permission_and_only_an_explicit_stop_ends_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    let test = TestHub::new();
    let project = test.project("sample");
    let workspace = test.workspace(&project, "alder");
    let instance = test.workspace_record(&workspace).instance_id;
    let chat = test.chat(&workspace, SessionStatus::Idle, vec![]);
    let unrelated = test.chat(&test.workspace(&project, "elm"), SessionStatus::Idle, vec![]);
    let hub = test.hub();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let run = RunId::new(41);
    let (mut worker, listener, first, caller) = runtime.block_on(async {
        let listener = listen(dir.path()).await;
        let given = ticket(hub, &listener, &instance).await;
        let mut worker = start(given, dir.path(), BUILD).await;
        let first = timeout(WITHIN, accept(hub, &listener)).await.unwrap().unwrap();
        let caller = timeout(WITHIN, next(&mut worker.connected)).await.unwrap();
        assert_eq!(first.instance(), &instance);
        assert_eq!(caller.computer_permission(chat.clone(), run).await, Ok(Permission::ChatUnavailable));
        test.runs_over(&first, &chat, run).await;
        test.runs_over(&first, &unrelated, run).await;
        (worker, listener, first, caller)
    });
    let client = test.connect("test").unwrap();
    assert_eq!(client.hub_status().unwrap().workers, 0);
    test.update_hub_settings(|settings| settings.computer_on = Some(true));
    runtime.block_on(async {
        let (build, allowed) = tokio::join!(first.build(), caller.computer_permission(chat.clone(), run));
        assert_eq!(build.unwrap(), BUILD.version());
        assert_eq!(allowed, Ok(Permission::Allowed));
        assert_eq!(caller.computer_permission(unrelated, run).await, Ok(Permission::ChatUnavailable));
    });
    test.update_hub_settings(|settings| settings.computer_on = Some(false));
    assert_eq!(runtime.block_on(caller.computer_permission(chat.clone(), run)), Ok(Permission::Disabled));
    test.update_hub_settings(|settings| settings.computer_on = Some(true));
    runtime.block_on(async {
        // Keep the original run through a delay before the first poll sends this request.
        let delayed = caller.computer_permission(chat.clone(), run);
        let newer = RunId::new(42);
        test.runs_over(&first, &chat, newer).await;
        assert_eq!(delayed.await, Ok(Permission::ChatUnavailable));
        assert_eq!(caller.computer_permission(chat.clone(), newer).await, Ok(Permission::Allowed));

        drop(first);
        let again = timeout(WITHIN, accept(hub, &listener)).await.unwrap().unwrap();
        let current = timeout(WITHIN, next(&mut worker.connected)).await.unwrap();
        assert_eq!(caller.computer_permission(chat.clone(), newer).await, Err(rrpc::Error::Disconnected));
        assert_eq!(current.computer_permission(chat.clone(), newer).await, Ok(Permission::ChatUnavailable));
        let open = test.runs_over(&again, &chat, newer).await;
        assert_eq!(current.computer_permission(chat.clone(), newer).await, Ok(Permission::Allowed));
        open.close().await.unwrap();
        assert_eq!(current.computer_permission(chat, newer).await, Ok(Permission::ChatUnavailable));
        assert_eq!(again.build().await.unwrap(), BUILD.version());
        assert_eq!(again.shutdown().await, Ok(StopOutcome::Stopping));
        timeout(WITHIN, worker.task).await.unwrap().unwrap().unwrap();
        listener.close().await;
    });
}

#[test]
fn a_disconnect_before_the_shutdown_reply_stops_only_the_worker_that_latched_it() {
    let dir = tempfile::tempdir().unwrap();
    let test = TestHub::new();
    let workspace = test.workspace(&test.project("project"), "birch");
    let instance = test.workspace_record(&workspace).instance_id;
    let hub = test.hub();
    within(async {
        let listener = listen(dir.path()).await;
        let mut first = start(ticket(hub, &listener, &instance).await, dir.path(), BUILD).await;
        let original = accept(hub, &listener).await.unwrap();
        next(&mut first.connected).await.disconnect_before_shutdown_reply();

        assert_eq!(original.shutdown().await, Err(rrpc::Error::Disconnected));
        first.task.await.unwrap().unwrap();

        let build = Build::from_stamp(Some("replacement"), Some("124"));
        let second = start(ticket(hub, &listener, &instance).await, dir.path(), build).await;
        let replacement = accept(hub, &listener).await.unwrap();
        assert_eq!(replacement.build().await.unwrap(), build.version());
        drop(replacement);
        let redialed = accept(hub, &listener).await.unwrap();
        assert_eq!(redialed.build().await.unwrap(), build.version());
        assert_eq!(redialed.shutdown().await, Ok(StopOutcome::Stopping));
        second.task.await.unwrap().unwrap();
        listener.close().await;
    });
}

#[test]
fn an_instance_without_a_workspace_cannot_grant_access_and_losing_its_key_revokes_control() {
    let dir = tempfile::tempdir().unwrap();
    let test = TestHub::new();
    let instance = InstanceId::from("image-build");
    let hub = test.hub();
    hub.store().instance_creating(&instance, &ProviderName::from(ProviderName::LOCAL)).unwrap();
    hub.store().instance_made(&instance).unwrap();
    test.update_hub_settings(|settings| settings.computer_on = Some(true));
    within(async {
        let listener = listen(dir.path()).await;
        let mut worker = start(ticket(hub, &listener, &instance).await, dir.path(), BUILD).await;
        let link = accept(hub, &listener).await.unwrap();
        let caller = next(&mut worker.connected).await;
        let check = || caller.computer_permission("chat".into(), RunId::new(1));
        assert_eq!(link.build().await.unwrap(), BUILD.version());
        assert_eq!(check().await, Ok(Permission::Unsupported));
        assert_eq!(link.tools_for(&"w".into(), &"chat".into()).await, Err(rrpc::Error::Unauthorized));

        hub.store().forget_dialing_worker(&instance).unwrap();
        assert_eq!(check().await, Err(rrpc::Error::Unauthorized));
        assert_eq!(link.build().await, Err(rrpc::Error::Unauthorized));
        assert_eq!(link.bind_github().await, Err(rrpc::Error::Unauthorized));
        drop(link);
        assert!(accept(hub, &listener).await.is_none());
        assert_eq!(worker.task.await.unwrap().unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
        listener.close().await;
    });
}

#[test]
fn a_delayed_admission_cannot_displace_a_newer_link_or_spend_a_replacement_ticket() {
    let dir = tempfile::tempdir().unwrap();
    let test = TestHub::new();
    let workspace = test.workspace(&test.project("project"), "rowan");
    let instance = test.workspace_record(&workspace).instance_id;
    let hub = test.hub();
    within(async {
        let listener = listen(dir.path()).await;
        let given = ticket(hub, &listener, &instance).await;
        let worker = endpoint(&given).await;
        let (admitted, first) = tokio::join!(worker.dial_admitted_v7(&given.secret), accept(hub, &listener));
        assert_eq!(admitted.unwrap().0, instance);
        drop(first.unwrap());

        let replacement = endpoint(&given).await;
        let unused = ticket(hub, &listener, &instance).await;
        for (late, secret, keep_open) in [(&worker, &given.secret, false), (&replacement, &unused.secret, true)] {
            let (old, incoming) =
                tokio::join!(late.dial_v7(), async { listener.accept().await.unwrap().await.unwrap() });
            let old = old.unwrap();
            // Hold the first bytes until a newer connection has been admitted.
            let mut pending = std::pin::pin!(hub.admit_worker_v7(incoming));
            tokio::select! {
                biased;
                _ = &mut pending => panic!("no ticket has arrived"),
                () = std::future::ready(()) => {}
            }
            let (newer, link) = tokio::join!(worker.dial_admitted_v7(&given.secret), accept(hub, &listener));
            let (id, wire) = newer.unwrap();
            assert_eq!(id, instance);
            let active = keep_open.then_some(link.unwrap());

            let (mut send, _read) = old.open_bi().await.unwrap();
            connection_iroh::write_frame(&mut send, &Admission { secret: secret.clone() }).await.unwrap();
            assert!(pending.await.unwrap().is_none());
            if let Some(link) = active {
                tokio::select! {
                    result = link.build() => panic!("the current link lost control: {result:?}"),
                    request = wire.accept_bi() => { request.unwrap(); }
                }
            }
            let (again, current) = tokio::join!(worker.dial_admitted_v7(&given.secret), accept(hub, &listener));
            assert_eq!(again.unwrap().0, instance);
            drop(current.unwrap());
        }
        // Use a fresh key so key-based readmission cannot hide a spent ticket.
        let fresh = endpoint(&unused).await;
        let (replaced, link) = tokio::join!(fresh.dial_admitted_v7(&unused.secret), accept(hub, &listener));
        assert_eq!(replaced.unwrap().0, instance);
        drop(link.unwrap());
        listener.close().await;
    });
}

#[test]
fn a_disconnect_before_admission_recovers_only_the_same_key_and_a_new_worker_displaces_the_old_link() {
    let dir = tempfile::tempdir().unwrap();
    let test = TestHub::new();
    let project = test.project("project");
    let first = test.workspace_record(&test.workspace(&project, "ash")).instance_id;
    let other = test.workspace_record(&test.workspace(&project, "oak")).instance_id;
    let hub = test.hub();
    within(async {
        let listener = listen(dir.path()).await;
        let given = ticket(hub, &listener, &first).await;
        let worker = endpoint(&given).await;
        let different = endpoint(&given).await;
        let present = async {
            let wire = worker.dial_v7().await.unwrap();
            let (mut send, unread) = wire.open_bi().await.unwrap();
            connection_iroh::write_frame(&mut send, &Admission { secret: given.secret.clone() }).await.unwrap();
            (wire, send, unread)
        };
        let (unread, admitted) = tokio::join!(present, accept(hub, &listener));
        assert_eq!(admitted.as_ref().unwrap().instance(), &first);
        drop(unread);
        drop(admitted);

        let (other_key, refused) = tokio::join!(different.dial_admitted_v7(&given.secret), accept(hub, &listener));
        assert!(matches!(other_key, Err(DialError::Refused(_))));
        assert!(refused.is_none());
        let (retry, previous) = tokio::join!(worker.dial_admitted_v7(&given.secret), accept(hub, &listener));
        let (id, _original) = retry.unwrap();
        assert_eq!(id, first);
        let another = ticket(hub, &listener, &other).await;
        let (recovered, held) = tokio::join!(worker.dial_admitted_v7(&another.secret), accept(hub, &listener));
        let (id, _kept) = recovered.unwrap();
        assert_eq!(id, first);
        let held = held.unwrap();
        assert_eq!(previous.as_ref().unwrap().bind_github().await, Err(rrpc::Error::Disconnected));
        assert_eq!(previous.unwrap().shutdown().await, Err(rrpc::Error::Disconnected));
        let (fresh, second) = tokio::join!(different.dial_admitted_v7(&another.secret), accept(hub, &listener));
        assert_eq!(fresh.unwrap().0, other, "the known key left the other instance's ticket untouched");
        drop(second);

        let replacement = endpoint(&given).await;
        let new = ticket(hub, &listener, &first).await;
        let (accepted, replacing) = tokio::join!(replacement.dial_admitted_v7(&new.secret), accept(hub, &listener));
        let (id, _replacement) = accepted.unwrap();
        assert_eq!(id, first);
        assert_eq!(held.closed().await, rrpc::Error::Disconnected);
        assert_eq!(held.shutdown().await, Err(rrpc::Error::Unauthorized));
        let (old, refused) = tokio::join!(worker.dial_admitted_v7(&given.secret), accept(hub, &listener));
        assert!(matches!(old, Err(DialError::Refused(_))));
        assert!(refused.is_none());
        drop(replacing);
        listener.close().await;
    });
}

/// On a separate thread, which is left if the hub never returns, so that fails the test rather than hanging it.
#[test]
fn a_worker_that_dials_again_before_its_link_is_taken_doesnt_hold_up_the_hub() {
    let (took, taken) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let dir = tempfile::tempdir().unwrap();
        let test = TestHub::new();
        let workspace = test.workspace(&test.project("project"), "birch");
        let instance = test.workspace_record(&workspace).instance_id;
        let hub = test.hub();
        within(async {
            let listener = listen(dir.path()).await;
            let given = ticket(hub, &listener, &instance).await;
            let worker = endpoint(&given).await;
            for _ in 0..2 {
                let (link, dialed) = tokio::join!(accept(hub, &listener), worker.dial_admitted_v7(&given.secret));
                assert_eq!(dialed.unwrap().0, instance);
                hub.accept_worker_v7(link.unwrap());
            }
            listener.close().await;
        });
        took.send(()).unwrap();
    });
    taken.recv_timeout(2 * WITHIN).expect("the hub to take the newer link");
}
