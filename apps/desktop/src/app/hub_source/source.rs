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

use super::super::{ConnectionFailure, StoppedHub, Unconnected};

#[derive(Clone, Debug)]
pub struct HubSource {
    pub paths: Paths,
    /// A paired hub, or this machine when absent.
    pub remote: Option<PairedHub>,
    local: LocalTransport,
    pub build_number: Option<u64>,
    /// A picture of the app sets a fixed one, so it doesn't change with the version.
    pub build_version: &'static str,
    pub stopped: Stopped,
}

type DirectConnect = Arc<dyn Fn(&Introduction) -> Result<Connection, ClientError> + Send + Sync>;

#[derive(Clone)]
enum LocalTransport {
    Daemon(Daemon),
    Direct(DirectConnect),
}

impl std::fmt::Debug for LocalTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Daemon(daemon) => f.debug_tuple("Daemon").field(daemon).finish(),
            Self::Direct(_) => f.debug_tuple("Direct").field(&"..").finish(),
        }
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
pub(in super::super) fn may_restart(hub: &HubStatus, app_build: Option<u64>) -> bool {
    let older_build = matches!((hub.build_number, app_build), (Some(hub), Some(app)) if hub < app);
    hub.on_demand && (older_build || hub.protocol_version < protocol::client::CLIENT_PROTOCOL_VERSION)
}

/// Whether to replace the hub: when it may restart, and only if that cuts nothing off, as [`HubStatus::is_idle`] says.
pub(in super::super) fn should_replace(hub: &HubStatus, app_build: Option<u64>) -> bool {
    may_restart(hub, app_build) && hub.is_idle()
}

pub(in super::super) fn runs_more_than(now: &HubStatus, said: &HubStatus) -> bool {
    now.running_sessions > said.running_sessions
        || now.running_setups > said.running_setups
        || now.open_terminals > said.open_terminals
}

/// One that keeps its workers running for the next hub, so a restart stops none of its agents.
pub(in super::super) fn restarts_at_once(hub: &HubStatus, app_build: Option<u64>) -> bool {
    may_restart(hub, app_build) && hub.keeps_workers
}

/// The oldest worker protocol the hub runs, for a hub the app restarts once it has updated, and whose workers outlive
/// the restart. A hub from before it said is taken to run workers as old as this app's own hub speaks. *Unconfirmed:*
/// how old they're taken to be.
pub(in super::super) fn workers_to_keep(hub: &HubStatus) -> Option<u32> {
    (hub.on_demand && hub.keeps_workers)
        .then(|| hub.oldest_running_worker_protocol.unwrap_or(protocol::worker::HUB_SPEAKS.oldest))
}

/// Whether the hub runs workers older than the ones a hub of this build starts, which the update has to keep, so the
/// oldest can still rise.
pub(in super::super) fn runs_older_workers(hub: &HubStatus) -> bool {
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
            local: LocalTransport::Daemon(daemon),
            build_number,
            build_version,
            stopped: Stopped::default(),
        }
    }

    /// Connects directly through `connect` (such as an in-process `TestHub` pipe) instead of dialing a local daemon.
    pub fn direct(
        paths: Paths,
        build: Build,
        connect: impl Fn(&Introduction) -> Result<Connection, ClientError> + Send + Sync + 'static,
    ) -> Self {
        let (build_number, build_version) = (build.number(), build.version());
        Self {
            paths,
            remote: None,
            local: LocalTransport::Direct(Arc::new(connect)),
            build_number,
            build_version,
            stopped: Stopped::default(),
        }
    }

    /// Replaces the local transport with a direct connector while keeping `paths` and build settings.
    #[must_use]
    pub fn with_direct(
        mut self,
        connect: impl Fn(&Introduction) -> Result<Connection, ClientError> + Send + Sync + 'static,
    ) -> Self {
        self.local = LocalTransport::Direct(Arc::new(connect));
        self
    }

    pub fn daemon(&self) -> Option<&Daemon> {
        match &self.local {
            LocalTransport::Daemon(daemon) => Some(daemon),
            LocalTransport::Direct(_) => None,
        }
    }

    pub fn daemon_mut(&mut self) -> Option<&mut Daemon> {
        match &mut self.local {
            LocalTransport::Daemon(daemon) => Some(daemon),
            LocalTransport::Direct(_) => None,
        }
    }

    /// Opens an auxiliary local connection (such as for `PairingWait`) without starting a hub.
    pub(crate) fn connect_local(&self, client: &str) -> Result<Connection, ClientError> {
        match &self.local {
            LocalTransport::Daemon(_) => local_hub::connect_local(&self.paths, client),
            LocalTransport::Direct(connect) => connect(&Introduction::from(client)),
        }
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
        let introduction = match super::super::this_device::this_device(&self.paths.data_dir) {
            Some(device) => Introduction::on("desktop", device),
            None => Introduction::from("desktop"),
        };
        match &self.local {
            LocalTransport::Direct(connect) => connect(&introduction).map_err(ConnectError::Client),
            LocalTransport::Daemon(daemon) => {
                let starting = if self.stopped.is_held() { Starting::Never } else { Starting::IfNoneRuns };
                local_hub::connect(&self.paths, daemon, introduction, starting)
            }
        }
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
