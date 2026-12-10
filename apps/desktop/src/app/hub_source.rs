use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use client_core::link::{Connect, Lost, Refused};
use client_core::{ClientError, Connection, IdleStop, Introduction, Restart};
use client_dial::PairedHub;
use client_endpoint::Route;
use local_hub::{ConnectError, Daemon, Starting};
use protocol::Build;
use protocol::client::HubStatus;
use protocol::model::HubKey;
use protocol::paths::Paths;

use super::{ConnectionFailure, StoppedHub, Unconnected};

#[derive(Clone, Debug)]
pub struct HubSource {
    pub paths: Paths,
    /// A paired hub, or this machine when absent.
    pub remote: Option<PairedHub>,
    pub daemon: Daemon,
    pub build_number: Option<u64>,
    /// A picture of the app sets a fixed one, so it doesn't change with the version.
    pub build_version: &'static str,
    pub stopped: Stopped,
    direct: Direct,
}

#[cfg(any(test, feature = "testing"))]
type DirectFn = Arc<dyn Fn(&Introduction) -> Result<Connection, ClientError> + Send + Sync>;

#[cfg(any(test, feature = "testing"))]
#[derive(Clone, Default)]
struct Direct(Option<DirectFn>);

#[cfg(any(test, feature = "testing"))]
impl std::fmt::Debug for Direct {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Direct").field(&self.0.as_ref().map(|_| "..")).finish()
    }
}

#[cfg(any(test, feature = "testing"))]
impl Direct {
    fn none() -> Self {
        Self(None)
    }

    fn to(connect: impl Fn(&Introduction) -> Result<Connection, ClientError> + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(connect)))
    }

    fn connect(&self, introduction: &Introduction) -> Option<Result<Connection, ClientError>> {
        self.0.as_ref().map(|connect| connect(introduction))
    }
}

#[cfg(not(any(test, feature = "testing")))]
#[derive(Clone, Debug, Default)]
struct Direct;

#[cfg(not(any(test, feature = "testing")))]
impl Direct {
    fn none() -> Self {
        Self
    }

    #[expect(clippy::unused_self, reason = "matches the testing build's Direct::connect signature")]
    fn connect(&self, _introduction: &Introduction) -> Option<Result<Connection, ClientError>> {
        None
    }
}

/// The app starts no hub until someone starts it again, though it connects to one that's running. Every copy of a
/// [`HubSource`] shares it, since the link connects with its own copy.
#[derive(Clone, Debug, Default)]
pub struct Stopped(Arc<AtomicBool>);

impl Stopped {
    /// Marks the hub as stopped from before it's asked to stop, so the link, which connects again as soon as the hub
    /// has gone, finds it held.
    pub fn hold(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub(crate) fn release(&self) {
        self.0.store(false, Ordering::SeqCst);
    }

    pub(crate) fn is_held(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Connects to a paired hub by this app's key.
fn connect_remote(hub: &PairedHub) -> Result<Connection, ClientError> {
    // Waits for the credential store to give the key, since a key kept in a file would be one the hub never listed. One
    // it refuses is for the person to fix, not for another try.
    let key = local_hub::paired_key().map_err(|e| ClientError::NoKey(e.to_string()))?;
    client_dial::connect(hub, &key, Route::Any, "desktop")
}

/// Whether this app may restart this hub. Only one a client started, and only an older one, so two versions
/// can't keep replacing each other's hub. A newer hub may have written what this app's hub can't open. Older is by
/// build number, which a build without one never is, or by protocol, which every build has. A hub only takes a client
/// on its own protocol, so that only counts across a real break.
pub(super) fn may_restart(hub: &HubStatus, app_build: Option<u64>) -> bool {
    let older_build = matches!((hub.build_number, app_build), (Some(hub), Some(app)) if hub < app);
    hub.on_demand && (older_build || hub.protocol_version < protocol::client::CLIENT_PROTOCOL_VERSION)
}

/// Whether to replace the hub: when it may restart, and only if that cuts nothing off, as [`HubStatus::is_idle`] says.
pub(super) fn should_replace(hub: &HubStatus, app_build: Option<u64>) -> bool {
    may_restart(hub, app_build) && hub.is_idle()
}

pub(super) fn runs_more_than(now: &HubStatus, said: &HubStatus) -> bool {
    now.running_sessions > said.running_sessions
        || now.running_setups > said.running_setups
        || now.open_terminals > said.open_terminals
}

/// One that keeps its workers running for the next hub, so a restart stops none of its agents.
pub(super) fn restarts_at_once(hub: &HubStatus, app_build: Option<u64>) -> bool {
    may_restart(hub, app_build) && hub.keeps_workers
}

/// The oldest worker protocol the hub runs, for a hub the app restarts once it has updated, and whose workers outlive
/// the restart. A hub from before it said is taken to run workers as old as this app's own hub speaks. *Unconfirmed:*
/// how old they're taken to be.
pub(super) fn workers_to_keep(hub: &HubStatus) -> Option<u32> {
    (hub.on_demand && hub.keeps_workers)
        .then(|| hub.oldest_running_worker_protocol.unwrap_or(protocol::worker::HUB_SPEAKS.oldest))
}

/// Whether the hub runs workers older than the ones a hub of this build starts, which the update has to keep, so the
/// oldest can still rise.
pub(super) fn runs_older_workers(hub: &HubStatus) -> bool {
    workers_to_keep(hub).is_some_and(|oldest| oldest < protocol::worker::HUB_SPEAKS.newest)
}

impl HubSource {
    /// The paired hub's key, or `None` for this machine's hub.
    pub(crate) fn hub_key(&self) -> Option<&HubKey> {
        self.remote.as_ref().map(|hub| &hub.hub_key)
    }

    pub fn paths() -> anyhow::Result<Paths> {
        protocol::paths::resolve(|name| std::env::var(name).ok()).map_err(anyhow::Error::msg)
    }

    /// This machine's hub, started from `daemon` where none runs.
    pub fn local(paths: Paths, daemon: Daemon, build: Build) -> Self {
        let (build_number, build_version) = (build.number(), build.version());
        Self {
            paths,
            remote: None,
            daemon,
            build_number,
            build_version,
            stopped: Stopped::default(),
            direct: Direct::none(),
        }
    }

    /// Connects directly through `connect` instead of dialing a local daemon via `local-hub`.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn with_direct(
        mut self,
        connect: impl Fn(&Introduction) -> Result<Connection, ClientError> + Send + Sync + 'static,
    ) -> Self {
        self.direct = Direct::to(connect);
        self
    }

    /// The hub has the last word on whether it's idle, and one that's busy after all is kept. One restarting that's
    /// still finishing, as with a setup script running, is used until it goes.
    fn connect_or_replace(&self) -> Result<(Connection, Option<HubStatus>), ConnectError> {
        if let Some(remote) = &self.remote {
            return Ok((connect_remote(remote)?, None));
        }
        let mut client = self.connect_or_start()?;
        let mut status = client.hub_status()?;
        if restarts_at_once(&status, self.build_number) {
            match client_core::restart_hub(&client)? {
                Restart::Exited => client = self.connect_or_start()?,
                // Not read again, since it can go at any moment.
                Restart::Finishing => return Ok((client, Some(status))),
            }
            status = client.hub_status()?;
        } else if should_replace(&status, self.build_number) {
            match client_core::stop_hub_if_idle(&client)? {
                IdleStop::Stopped => client = self.connect_or_start()?,
                IdleStop::Busy => {}
            }
            status = client.hub_status()?;
        }
        Ok((client, Some(status)))
    }

    /// Says in its hello which device this is, so the hub knows which has a chat's conversation.
    fn connect_or_start(&self) -> Result<Connection, ConnectError> {
        let introduction = match super::this_device::this_device(&self.paths.data_dir) {
            Some(device) => Introduction::on("desktop", device),
            None => Introduction::from("desktop"),
        };
        if let Some(connected) = self.direct.connect(&introduction) {
            return connected.map_err(ConnectError::Client);
        }
        let starting = if self.stopped.is_held() { Starting::Never } else { Starting::IfNoneRuns };
        local_hub::connect(&self.paths, &self.daemon, introduction, starting)
    }
}

/// A failure of this machine's hub waits for a person, since only one can start a hub that failed to start. A stopped
/// service is tried again by itself, so the app connects once it's started, whoever starts it.
impl Connect for HubSource {
    type Failure = Unconnected;
    type With = Option<HubStatus>;

    fn connect(&mut self) -> Result<(Connection, Option<HubStatus>), Refused<Unconnected>> {
        let local = self.remote.is_none();
        self.connect_or_replace().map_err(|e| {
            let e = match e {
                ConnectError::ServiceStopped(manager) => return refused_stopped(StoppedHub::Service(manager)),
                ConnectError::NoneStarted => return refused_stopped(StoppedHub::Own),
                ConnectError::Client(e) => e,
            };
            if !local {
                return Refused::by(&e, Unconnected::Failed(ConnectionFailure::of(false, &e)));
            }
            let across = e.is_version_mismatch().then(|| local_hub::admin(&self.paths)?.status());
            match across {
                Some(Ok(status)) => Refused::for_a_person(Unconnected::AcrossABreak(status)),
                Some(Err(_)) | None => Refused::for_a_person(Unconnected::Failed(ConnectionFailure::of(true, &e))),
            }
        })
    }

    fn lost(&self, lost: &Lost) -> Unconnected {
        Unconnected::Failed(ConnectionFailure::of_follow(self.remote.is_none(), lost.to_string()))
    }
}

fn refused_stopped(stopped: StoppedHub) -> Refused<Unconnected> {
    Refused { failure: Unconnected::Stopped(stopped), again: stopped.is_tried_again() }
}

#[cfg(test)]
mod tests {
    use local_hub::service::launchd::launch_daemon;
    use local_hub::service::{Definition, Manager, Service};

    use super::*;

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
            requests: 1,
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
            ("a request under way", HubStatus { requests: 2, ..idle() }, Some(2), ASKED),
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
        let (build_number, build_version, stopped) = (None, "1.0.0", Stopped::default());
        let mut source =
            HubSource { paths, remote: None, daemon, build_number, build_version, stopped, direct: Direct::default() };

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
}
