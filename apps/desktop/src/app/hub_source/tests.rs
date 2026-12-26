use client_core::link::Connect as _;
use local_hub::Daemon;
use local_hub::service::launchd::launch_daemon;
use local_hub::service::{Definition, Manager, Service};
use protocol::Build;
use protocol::client::HubStatus;

use super::super::{StoppedHub, Unconnected};
use super::{HubSource, may_restart, runs_more_than, runs_older_workers, workers_to_keep};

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

#[test]
fn only_an_older_on_demand_hub_that_keeps_workers_restarts_whatever_is_running() {
    let older = || HubStatus { keeps_workers: true, ..older_idle_hub() };
    let busy = HubStatus { running_sessions: 2, running_setups: 1, open_terminals: 1, requests: 2, ..older() };
    assert!(may_restart(&older(), Some(2)));
    assert!(may_restart(&busy, Some(2)));
    assert!(!may_restart(&older_idle_hub(), Some(2)));
    assert!(!may_restart(&older(), Some(1)));
    assert!(!may_restart(&older(), Some(0)));
    assert!(!may_restart(&older(), None));
    assert!(!may_restart(&HubStatus { build_number: None, ..older() }, Some(2)));
    assert!(!may_restart(&HubStatus { on_demand: false, ..older() }, Some(2)));
    assert!(!may_restart(&HubStatus { started_by: Some(protocol::client::HubStart::AsService), ..older() }, Some(2)));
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
        launcher: None,
        working_dir: home.clone().into(),
        log: paths.log.clone(),
        environment,
    };
    std::fs::write(&definition.path, launch_daemon(&service)).unwrap();
    let daemon = Daemon::in_place("/nonexistent/roundhoused").with_service_defined_at(definition);
    let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
    let mut source = HubSource::local(runtime.handle().clone(), paths, daemon, Build::UNSTAMPED);
    source.build_version = "1.0.0";

    let Err(refused) = source.connect() else { panic!("connected with no hub running") };

    let service = Unconnected::Stopped(StoppedHub::Service(Manager::Launchd));
    assert_eq!(refused.failure, service);
    assert!(refused.again);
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
    let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
    let mut source = HubSource::local(runtime.handle().clone(), paths, Daemon::in_place("unused"), Build::UNSTAMPED);
    source.build_number = Some(1);
    source.remote = Some(crate::app::hubs::tests::remote("another"));
    assert!(!source.retire_for_update().unwrap(), "no local hub");

    let running = HubStatus { keeps_workers: true, running_sessions: 2, running_setups: 1, ..older_idle_hub() };
    for (status, expected) in [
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
        assert!(calls.next().is_none());
    }
}
