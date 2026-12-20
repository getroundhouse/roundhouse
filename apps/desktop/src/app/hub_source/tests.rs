use client_core::link::Connect as _;
use local_hub::Daemon;
use local_hub::service::launchd::launch_daemon;
use local_hub::service::{Definition, Manager, Service};
use protocol::Build;
use protocol::client::HubStatus;

use super::super::{StoppedHub, Unconnected};
use super::{
    HubSource, may_restart, restarts_at_once, runs_more_than, runs_older_workers, should_replace, workers_to_keep,
};

/// One this app should replace. Each test changes only what it's about.
fn older_idle_hub() -> HubStatus {
    HubStatus {
        pid: 1,
        hub_version: "older".to_string(),
        protocol_version: protocol::client::CLIENT_PROTOCOL_VERSION,
        started_at_ms: 0,
        workers: 0,
        running_sessions: 0,
        clients: 1,
        on_demand: true,
        started_by: None,
        build_number: Some(1),
        running_setups: 0,
        requests: 0,
        keeping_awake: false,
        keeps_workers: false,
        oldest_protocol_version: None,
        oldest_running_worker_protocol: None,
        open_terminals: 0,
    }
}

#[test]
fn more_agents_setups_or_terminals_than_were_said_is_more_running() {
    let said = HubStatus { running_sessions: 1, running_setups: 1, open_terminals: 1, ..older_idle_hub() };

    assert!(runs_more_than(&HubStatus { running_sessions: 2, ..said.clone() }, &said));
    assert!(runs_more_than(&HubStatus { running_setups: 2, ..said.clone() }, &said));
    assert!(runs_more_than(&HubStatus { open_terminals: 2, ..said.clone() }, &said));
    assert!(!runs_more_than(&said, &said));
    assert!(!runs_more_than(&HubStatus { running_sessions: 0, open_terminals: 0, ..said.clone() }, &said));
}

#[test]
fn an_update_keeps_the_oldest_workers_of_a_hub_it_restarts_with_them_running() {
    let hub = HubStatus { keeps_workers: true, oldest_running_worker_protocol: Some(4), ..older_idle_hub() };

    assert_eq!(workers_to_keep(&hub), Some(4));
    let from_before = HubStatus { oldest_running_worker_protocol: None, ..hub.clone() };
    assert_eq!(workers_to_keep(&from_before), Some(protocol::worker::HUB_SPEAKS.oldest));
    assert_eq!(workers_to_keep(&HubStatus { on_demand: false, ..hub.clone() }), None, "started by hand");
    assert_eq!(workers_to_keep(&HubStatus { keeps_workers: false, ..hub }), None, "its workers stop with it");
}

#[test]
fn the_app_reads_the_status_again_only_while_the_hub_runs_older_workers_to_keep() {
    let newest = protocol::worker::HUB_SPEAKS.newest;
    let hub = HubStatus { keeps_workers: true, oldest_running_worker_protocol: Some(newest), ..older_idle_hub() };

    assert!(!runs_older_workers(&hub), "only workers as new as itself");
    let older = HubStatus { oldest_running_worker_protocol: Some(newest - 1), ..hub.clone() };
    assert!(runs_older_workers(&older));
    assert!(!runs_older_workers(&HubStatus { keeps_workers: false, ..older }), "none to keep");
}

/// Replaced without asking, as an older hub a client started is while that cuts nothing off.
const REPLACED: [bool; 3] = [true, true, false];
/// Restarted only once someone asks, as a busy one is.
const ASKED: [bool; 3] = [true, false, false];
/// Restarted at once, as a busy one that keeps its workers is.
const AT_ONCE: [bool; 3] = [true, false, true];
const LEFT: [bool; 3] = [false; 3];

/// Each case's flags are `[may_restart, should_replace, restarts_at_once]`.
fn restarts() -> Vec<(&'static str, HubStatus, Option<u64>, [bool; 3])> {
    let idle = older_idle_hub;
    let busy = HubStatus { running_sessions: 2, running_setups: 1, clients: 3, requests: 2, ..idle() };
    let keeps = HubStatus { keeps_workers: true, ..idle() };
    let older_protocol = HubStatus { protocol_version: protocol::client::CLIENT_PROTOCOL_VERSION - 1, ..idle() };
    let newer_protocol = HubStatus { protocol_version: protocol::client::CLIENT_PROTOCOL_VERSION + 1, ..idle() };
    vec![
        ("an older idle hub a client started", idle(), Some(2), REPLACED),
        ("with idle workers", HubStatus { workers: 3, ..idle() }, Some(2), REPLACED),
        // One that's only connected, such as the app on another device, connects again to the next hub, so it
        // would otherwise keep the update waiting for as long as it stays open.
        ("with another client connected", HubStatus { clients: 2, ..idle() }, Some(2), REPLACED),
        ("the same build", idle(), Some(1), LEFT),
        ("a newer build", HubStatus { build_number: Some(3), ..idle() }, Some(2), LEFT),
        ("an app with no build number", idle(), None, LEFT),
        ("a hub with no build number", HubStatus { build_number: None, ..idle() }, Some(2), LEFT),
        ("started by hand", HubStatus { on_demand: false, ..idle() }, Some(2), LEFT),
        ("an agent running", HubStatus { running_sessions: 1, ..idle() }, Some(2), ASKED),
        ("a setup running", HubStatus { running_setups: 1, ..idle() }, Some(2), ASKED),
        // Replacing it would end its shell.
        ("a terminal open", HubStatus { open_terminals: 1, ..idle() }, Some(2), ASKED),
        ("a request under way", HubStatus { requests: 1, ..idle() }, Some(2), ASKED),
        // One that stops its workers waits until it's idle.
        ("busy", busy.clone(), Some(2), ASKED),
        // Since a restart stops none of its agents, what's running on it doesn't matter.
        ("busy, keeping its workers", HubStatus { keeps_workers: true, ..busy }, Some(2), AT_ONCE),
        ("keeping its workers, the same build", keeps.clone(), Some(1), LEFT),
        ("keeping its workers, started by hand", HubStatus { on_demand: false, ..keeps }, Some(2), LEFT),
        // Older by protocol, whatever its build.
        ("an older protocol", HubStatus { build_number: None, ..older_protocol.clone() }, None, REPLACED),
        ("an older protocol, started by hand", HubStatus { on_demand: false, ..older_protocol }, None, LEFT),
        ("a newer protocol", HubStatus { build_number: None, ..newer_protocol }, None, LEFT),
    ]
}

#[test]
fn a_stopped_service_is_tried_again_by_itself() {
    let dir = tempfile::Builder::new().prefix("stopped-").tempdir_in("/tmp").unwrap();
    let home = dir.path().join("home").to_string_lossy().into_owned();
    let workspaces = dir.path().join("workspaces").to_string_lossy().into_owned();
    let paths = protocol::paths::resolve(|name| match name {
        protocol::paths::ENV_HOME => Some(home.clone()),
        protocol::paths::ENV_WORKSPACES => Some(workspaces.clone()),
        _ => None,
    })
    .unwrap();
    let definition = Definition { manager: Manager::Launchd, path: dir.path().join("hub.plist") };
    let environment = vec![(protocol::paths::ENV_HOME, home.clone())];
    let service = Service {
        user: "ada".into(),
        program: "roundhoused".into(),
        working_dir: home.clone().into(),
        log: paths.log.clone(),
        environment,
    };
    std::fs::write(&definition.path, launch_daemon(&service)).unwrap();
    let daemon = Daemon::in_place("/nonexistent/roundhoused").with_service_defined_at(definition);
    let mut source = HubSource::local(paths, daemon, Build::UNSTAMPED);
    source.build_version = "1.0.0";

    let Err(refused) = source.connect() else { panic!("connected with no hub running") };

    let service = Unconnected::Stopped(StoppedHub::Service(Manager::Launchd));
    assert_eq!(refused.failure, service);
    assert!(refused.again);
}

#[test]
fn the_app_restarts_only_an_older_hub_a_client_started_and_without_asking_only_one_that_loses_nothing() {
    for (name, hub, app, want) in restarts() {
        let got = [may_restart(&hub, app), should_replace(&hub, app), restarts_at_once(&hub, app)];

        assert_eq!(got, want, "{name}: [may restart, replaced, restarted at once]");
    }
}

#[test]
fn the_outgoing_app_retires_only_a_local_hub_that_can_leave_workers_running() {
    use client_core::stand_in_hub::{Does, pipe};
    use protocol::client::{ClientRequest, ClientResponse, HubStart, ReplyOutcome};

    let dir = tempfile::tempdir().unwrap();
    let paths = protocol::paths::resolve(|name| match name {
        protocol::paths::ENV_HOME => Some(dir.path().join("data").display().to_string()),
        protocol::paths::ENV_WORKSPACES => Some(dir.path().join("workspaces").display().to_string()),
        _ => None,
    })
    .unwrap();
    let mut source = HubSource::local(paths, Daemon::in_place("unused"), Build::UNSTAMPED);
    source.build_number = Some(1);
    source.remote = Some(crate::app::hubs::tests::remote("another"));
    assert!(!source.retire_for_update().unwrap(), "no local hub");

    let running = HubStatus { keeps_workers: true, running_sessions: 2, running_setups: 1, ..older_idle_hub() };
    for (status, expected) in [
        (running.clone(), Some(true)),
        (HubStatus { started_by: Some(HubStart::ByHand), ..running.clone() }, Some(false)),
        (HubStatus { started_by: Some(HubStart::AsService), ..running.clone() }, Some(false)),
        (HubStatus { build_number: Some(2), ..running }, Some(false)),
        (older_idle_hub(), None),
    ] {
        let (client, asked) = pipe(move |request| match request {
            ClientRequest::HubStatus => {
                Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::HubStatus(status.clone()))))
            }
            _ => Does::HangsUp,
        });
        let hub = source.clone().with_direct(move |_| Ok(client.clone()));
        assert_eq!(hub.retire_for_update().ok(), expected);
        let mut calls = asked.try_iter();
        assert!(matches!(calls.next(), Some(ClientRequest::Hello(_))));
        assert!(matches!(calls.next(), Some(ClientRequest::HubStatus)));
        if expected == Some(true) {
            assert!(matches!(calls.next(), Some(ClientRequest::HubRestart)));
        }
        assert!(calls.next().is_none());
    }
}
