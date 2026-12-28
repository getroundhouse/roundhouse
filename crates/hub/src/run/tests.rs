use std::time::Duration;

use protocol::computer::{Answer, Refusal};
use protocol::event::{CommandEnd, EventBody};
use protocol::fixtures::{approval_request, decided, on_computer, to_run};
use protocol::model::{
    ApprovalId, LineCounts, Observation, Observed, RunId, SessionStatus, WorkspaceId, WorkspaceStatus,
};
use rusqlite::Connection;

use super::*;
use crate::hub::WorkspaceLines;
use crate::hub::tests::{hub_in, hub_in_again};
use crate::store::tests::store_with_session;
use crate::store::{InstanceStage, Move};

#[test]
fn a_starting_hub_withdraws_its_own_requests_and_keeps_the_agents_open() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let chat = "s".into();
    let project = ApprovalId::for_project_change("project");
    let computer = ApprovalId::for_computer("computer");
    let worker = ApprovalId::from("worker");
    for (id, run) in [(&project, None), (&worker, Some(RunId::new(1))), (&computer, None)] {
        let body = approval_request(id.as_str(), to_run("ls")).into();
        store.append(&chat, run, &body, None, None, Some(SessionStatus::WaitingApproval.into())).unwrap();
    }

    recover(&store).unwrap();
    recover(&store).unwrap();

    assert_eq!(store.open_approvals(&chat).unwrap(), [worker]);
    assert_eq!(store.get_session(&chat).unwrap().session.status, SessionStatus::WaitingApproval);
    let events = store.read_events(&chat, protocol::model::Seq::FIRST, 10, u64::MAX, false).unwrap();
    let withdrawn: Vec<_> = events
        .into_iter()
        .filter_map(|event| {
            let EventBody::ApprovalResolved { approval_id, decision: None, .. } = event.body else { return None };
            Some(approval_id)
        })
        .collect();
    assert_eq!(withdrawn, [project, computer]);
}

/// The last hub was the only one watching them.
#[test]
fn a_starting_hub_says_what_it_can_of_each_command_left_unfinished() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let chat = "s".into();
    let [asked, allowed, running, done] =
        ["asked", "allowed", "running", "done"].map(|id| on_computer(id, "Mac", "make"));
    let approvals = [ApprovalId::for_computer("1"), ApprovalId::for_computer("2")].map(|id| id.to_string());
    let recorded = [
        asked.asked(),
        allowed.asked(),
        running.asked(),
        done.asked(),
        allowed.needs_approval(&approvals[1]),
        decided(&approvals[1], Answer::RunOnce.decision()),
        running.started(),
        done.started(),
        done.exited(0, "", ""),
        asked.needs_approval(&approvals[0]),
    ];
    for body in recorded {
        store.append(&chat, None, &body, None, None, None).unwrap();
    }

    recover(&store).unwrap();
    recover(&store).unwrap();

    let events = store.read_events(&chat, protocol::model::Seq::new(11), 20, u64::MAX, false).unwrap();
    let ends: Vec<_> = events
        .into_iter()
        .filter_map(|event| {
            let EventBody::CommandEnded { id, end, .. } = event.body else { return None };
            Some((id.to_string(), end))
        })
        .collect();
    let expired = CommandEnd::Refused { refusal: Refusal::Expired };
    let lost = |started| CommandEnd::Lost { started };
    let left = [("asked", expired), ("allowed", lost(false)), ("running", lost(true))];
    assert_eq!(ends, left.map(|(id, end)| (id.to_owned(), end)));
}

#[test]
fn a_half_made_workspace_is_discarded_and_its_instance_handed_over_to_be_destroyed() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut half_made = store.get_workspace(&"w".into()).unwrap();
    half_made.status = WorkspaceStatus::Creating;
    for (id, instance_id) in [("birch", "birch-vm"), ("cedar", "cedar-vm")] {
        (half_made.id, half_made.name, half_made.instance_id) = (id.into(), id.into(), instance_id.into());
        half_made.created_at_ms += 1;
        store.insert_workspace(&half_made, &crate::store::WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    }
    store.instance_made(&"cedar-vm".into()).unwrap();

    let unfinished = recover(&store).unwrap();

    let handed_over: Vec<_> =
        unfinished.instances.iter().map(|instance| (instance.id.to_string(), instance.stage)).collect();
    let destroying = |id: &str| (id.to_string(), InstanceStage::Destroying);
    assert_eq!(handed_over, [destroying("birch-vm"), destroying("cedar-vm")]);
    assert!(store.get_workspace(&"birch".into()).is_err(), "the workspace is discarded");
    assert!(store.get_workspace(&"cedar".into()).is_err(), "the workspace is discarded");
    assert!(store.get_workspace(&"w".into()).is_ok(), "a ready one stays");
}

/// How far it got is the worker's to say, so the record goes on saying what the last run was doing.
#[test]
fn a_workspace_left_being_archived_or_restored_is_handed_over_as_it_was_left() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut restoring = store.get_workspace(&"w".into()).unwrap();
    (restoring.id, restoring.name, restoring.instance_id) = ("birch".into(), "birch".into(), "birch-vm".into());
    restoring.status = WorkspaceStatus::Restoring;
    store.insert_workspace(&restoring, &crate::store::WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    store.start_move(&"w".into(), Move::Archive).unwrap().unwrap();

    let left = recover(&store).unwrap();

    let (ready, archived) = (WorkspaceId::from("w"), WorkspaceId::from("birch"));
    assert_eq!(left.moves, [(ready, Move::Archive), (archived, Move::Restore)]);
    assert_eq!(store.get_workspace(&"w".into()).unwrap().status, WorkspaceStatus::Archiving);
    assert_eq!(store.get_workspace(&"birch".into()).unwrap().status, WorkspaceStatus::Restoring);
}

/// Its worker can't tell this hub how it ended.
#[test]
fn a_starting_hub_records_a_setup_the_last_left_running_as_failed() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.set_workspace_setup(&"w".into(), protocol::model::SetupStatus::Running).unwrap();

    recover(&store).unwrap();

    let setup = store.get_workspace(&"w".into()).unwrap().setup;
    assert_eq!(setup, protocol::model::SetupStatus::Failed { code: None }, "it's left as the last run left it");
}

/// What GitHub is asked after a sign-in was only in the last hub's memory.
#[test]
fn a_starting_hub_records_every_sign_in_with_github_the_last_left_waiting_as_ended() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let waiting = protocol::fixtures::github_sign_in("s").status;
    store.start_github_sign_in(&"s".into(), &waiting).unwrap();

    recover(&store).unwrap();

    let statuses: Vec<_> =
        store.list_records().unwrap().github_sign_ins.into_iter().map(|sign_in| sign_in.status).collect();
    assert_eq!(statuses, [protocol::model::GithubSignInStatus::Ended]);
}

#[test]
fn letting_go_of_the_lock_stops_the_store_writing() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(store_with_session(dir.path()));
    let path = dir.path().join("hub.lock");
    let file = std::fs::File::create(&path).unwrap();
    file.try_lock().unwrap();
    let lock = HubLock { store: store.clone(), _lock: file };
    assert!(std::fs::File::open(&path).unwrap().try_lock().is_err(), "it's held");

    drop(lock);

    assert!(store.writer_is_held());
    // Once a process another test starts has run its program, since until then it has a copy of the lock's file, and
    // the lock goes with the last copy.
    waiting::thread::wait_ok(|| {
        std::fs::File::open(&path).unwrap().try_lock().map_err(|e| format!("the lock is still held: {e}"))
    });
}

/// Another process can hold up the write for seconds.
#[tokio::test]
async fn a_stopping_hub_lets_go_of_its_lock_once_its_observations_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let path = dir.path().join("hub.lock");
    let file = std::fs::File::create(&path).unwrap();
    file.try_lock().unwrap();
    // Another store, which letting go stops writing, so the hub's store is there for the next hub.
    let elsewhere = tempfile::tempdir().unwrap();
    let lock = HubLock { store: Arc::new(store_with_session(elsewhere.path())), _lock: file };
    let holder = Connection::open(dir.path().join("github-cache.db")).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let lines = LineCounts { added: 3, removed: 1 };
    hub.observation_read::<WorkspaceLines>("w".into(), lines, 1_000).await.result().unwrap();

    let letting_go = tokio::spawn({
        let hub = hub.clone();
        async move { let_go(&hub, lock).await }
    });

    waiting::task::wait("let_go never waited for its observations to be written", || {
        hub.pending_observation_writes() >= 2 || letting_go.is_finished()
    })
    .await;
    assert!(!letting_go.is_finished(), "it let go before the write");
    assert!(std::fs::File::open(&path).unwrap().try_lock().is_err(), "the lock went before the write");
    holder.execute_batch("ROLLBACK;").unwrap();
    waiting::task::for_signal("let_go to finish once the cache file was released", letting_go).await.unwrap();
    // Once a process another test starts has run its program, since until then it has a copy of the lock's file.
    let free = || std::fs::File::open(&path).unwrap().try_lock().is_ok();
    waiting::task::wait("the lock to be let go", free).await;
    drop(hub);
    let records = hub_in_again(dir.path()).records_list().await.unwrap();
    let [Observation::WorkspaceLines { lines: kept, .. }] = records.observations.as_slice() else {
        panic!("not only the lines: {:?}", records.observations);
    };
    assert_eq!(*kept, Observed::AsOf { value: lines, as_of_ms: 1_000 }, "the next hub has the write");
}

#[tokio::test(start_paused = true)]
async fn a_starting_hub_waits_out_a_brief_hold_on_its_lock_and_refuses_a_lasting_one() {
    let dir = tempfile::tempdir().unwrap();
    let lock = dir.path().join("hub.lock");
    std::fs::write(&lock, "").unwrap();
    let probe = std::fs::File::open(&lock).unwrap();
    probe.try_lock_shared().unwrap();
    let taking = tokio::spawn({
        let lock = lock.clone();
        async move { startup::take_lock_at(&lock).await }
    });

    tokio::time::advance(Duration::from_millis(100)).await;
    assert!(!taking.is_finished(), "lock acquisition should wait while the brief shared lock is held");
    drop(probe);
    tokio::time::advance(Duration::from_millis(10)).await;

    let _held = taking.await.unwrap().expect("waited out the brief shared lock");
    let refused = startup::take_lock_at(&lock).await;
    assert!(matches!(refused, Err(crate::error::HubError::AlreadyRunning(_))), "{refused:?}");
}

#[tokio::test]
async fn a_hub_that_takes_its_lock_forgets_where_the_last_hub_listened() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_str().unwrap().to_string();
    let paths = protocol::paths::resolve(|name| {
        matches!(name, protocol::paths::ENV_HOME | protocol::paths::HOME_VAR).then(|| home.clone())
    })
    .unwrap();
    let address_file = paths.data_dir.join(protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE);
    std::fs::write(&address_file, "where the last hub listened").unwrap();

    let _held = startup::take_lock(&paths).await.unwrap();

    assert!(!address_file.exists());
}

#[tokio::test]
async fn a_hub_with_its_lock_has_its_process_id_in_it_and_a_refused_one_leaves_it() {
    let dir = tempfile::tempdir().unwrap();
    let lock = dir.path().join("hub.lock");
    std::fs::write(&lock, "a longer text than an ID, left by the hub before").unwrap();

    let _held = startup::take_lock_at(&lock).await.unwrap();
    let refused = startup::take_lock_at(&lock).await;

    assert!(refused.is_err());
    assert_eq!(std::fs::read_to_string(&lock).unwrap(), std::process::id().to_string());
}
