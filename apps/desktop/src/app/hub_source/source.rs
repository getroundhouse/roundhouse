use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use client_core::link::{Connect, Lost, Refused};
use client_core::{ClientError, Connection, FollowError, Introduction, Restart, Serves};
use client_dial::PairedHub;
use client_endpoint::Route;
use computer_host::Host;
use local_hub::{ConnectError, Daemon, Starting};
use protocol::Build;
use protocol::client::{HubStart, HubStatus};
use protocol::computer::ComputerAccessClient;
use protocol::model::HubKey;
use protocol::paths::Paths;
use tokio::runtime::Handle;

use super::super::device_name::DeviceName;
use super::super::{ConnectionFailure, StoppedHub, Unconnected};

#[derive(Clone, Debug)]
pub struct HubSource {
    runtime: Handle,
    pub paths: Paths,
    /// A paired hub, or this machine when absent.
    pub remote: Option<PairedHub>,
    local: LocalTransport,
    pub(in crate::app) device_name: DeviceName,
    /// What the hub can do on this computer, or `None` where the app carries out nothing.
    pub(in crate::app) computer: Option<Host>,
    pub build_number: Option<u64>,
    /// A picture of the app sets a fixed one, so it doesn't change with the version.
    pub build_version: &'static str,
    pub stopped: Stopped,
    pub(in super::super) starting: Option<flume::Sender<bool>>,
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
fn connect_remote(runtime: &Handle, hub: &PairedHub, serves: Option<Serves>) -> Result<Connection, ClientError> {
    let key = local_hub::paired_key()?;
    let introduction = Introduction::on("desktop", "desktop").serving(serves);
    client_dial::connect_as(runtime, hub, &key, Route::Any, introduction)
}

/// Whether this app may restart this hub. Only one a client started, and only an older one, so two versions
/// can't keep replacing each other's hub. A newer hub may have written what this app's hub can't open.
pub(in super::super) fn may_restart(hub: &HubStatus, app_build: Option<u64>) -> bool {
    hub.start() == HubStart::OnDemand
        && hub.keeps_workers
        && matches!((hub.build_number, app_build), (Some(hub), Some(app)) if hub < app)
}

pub(in super::super) fn runs_more_than(now: &HubStatus, said: &HubStatus) -> bool {
    now.running_sessions > said.running_sessions
        || now.running_setups > said.running_setups
        || now.open_terminals > said.open_terminals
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
    pub fn runtime(&self) -> &Handle {
        &self.runtime
    }

    /// The paired hub's key, or `None` for this machine's hub.
    pub(crate) fn hub_key(&self) -> Option<&HubKey> {
        self.remote.as_ref().map(|hub| &hub.hub_key)
    }

    pub fn paths() -> anyhow::Result<Paths> {
        protocol::paths::resolve(|name| std::env::var(name).ok()).map_err(anyhow::Error::msg)
    }

    /// This machine's hub, started from `daemon` where none runs.
    pub fn local(runtime: Handle, paths: Paths, daemon: Daemon, build: Build) -> Self {
        let (build_number, build_version) = (build.number(), build.version());
        Self {
            runtime,
            paths,
            remote: None,
            local: LocalTransport::Daemon(daemon),
            device_name: DeviceName::default(),
            computer: None,
            build_number,
            build_version,
            stopped: Stopped::default(),
            starting: None,
        }
    }

    /// Connects directly through `connect` (such as an in-process `TestHub` pipe) instead of dialing a local daemon.
    pub fn direct(
        runtime: Handle,
        paths: Paths,
        build: Build,
        connect: impl Fn(&Introduction) -> Result<Connection, ClientError> + Send + Sync + 'static,
    ) -> Self {
        let (build_number, build_version) = (build.number(), build.version());
        Self {
            runtime,
            paths,
            remote: None,
            local: LocalTransport::Direct(Arc::new(connect)),
            device_name: DeviceName::default(),
            computer: None,
            build_number,
            build_version,
            stopped: Stopped::default(),
            starting: None,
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

    /// The old app can still speak to the hub it started. Only a local hub that keeps workers
    /// needs a replacement on Quit, even when a paired hub is on screen.
    pub(in super::super) fn retire_for_update(&self) -> client_core::Result<bool> {
        let client = match &self.local {
            LocalTransport::Daemon(_) if !local_hub::is_running(&self.paths) => return Ok(false),
            LocalTransport::Daemon(_) => local_hub::connect_running(&self.runtime, &self.paths, "desktop")?,
            LocalTransport::Direct(connect) => connect(&"desktop".into())?,
        };
        let status = client.hub_status()?;
        if status.start() != HubStart::OnDemand
            || matches!((status.build_number, self.build_number), (Some(hub), Some(app)) if hub > app)
        {
            return Ok(false);
        }
        if !status.keeps_workers {
            return Err(ClientError::Unexpected("this hub cannot restart without stopping its workers".into()));
        }
        client.restart_and_wait()?;
        Ok(true)
    }

    fn serves(&self) -> Option<Serves> {
        let host = self.computer.clone()?;
        Some(Serves::new(move |device| host.answering(device)))
    }

    /// Says on every connection what the hub can do here, including nothing.
    fn offer_computer(&self, client: &Connection) {
        if let Some(host) = &self.computer
            && let Some(hub) = client.application_client::<ComputerAccessClient>()
        {
            host.advertise(&self.runtime, hub);
        }
    }

    /// Stay connected while the hub finishes a setup script, a request or a prompt handoff.
    fn connect_or_replace(&self) -> Result<(Connection, Option<HubStatus>), ConnectError> {
        if let Some(remote) = &self.remote {
            return Ok((connect_remote(&self.runtime, remote, self.serves())?, None));
        }
        let mut client = self.connect_or_start()?;
        let mut status = client.hub_status()?;
        if may_restart(&status, self.build_number) && client_core::restart_hub(&client)? == Restart::Exited {
            client = self.connect_or_start()?;
            status = client.hub_status()?;
        }
        Ok((client, Some(status)))
    }

    /// Says in its hello what this computer is called. The hub knows it as the device its key is, which a chat's
    /// conversation is on.
    fn connect_or_start(&self) -> Result<Connection, ConnectError> {
        let introduction = Introduction::on("desktop", self.device_name.read()).serving(self.serves());
        match &self.local {
            LocalTransport::Direct(connect) => connect(&introduction).map_err(ConnectError::Client),
            LocalTransport::Daemon(daemon) => {
                let starting = if self.stopped.is_held() { Starting::Never } else { Starting::IfNoneRuns };
                let result =
                    local_hub::connect_with_start(&self.runtime, &self.paths, daemon, introduction, starting, || {
                        if let Some(changed) = &self.starting {
                            let _ = changed.send(true);
                        }
                    });
                if let Some(changed) = &self.starting {
                    let _ = changed.send(false);
                }
                result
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
        let connected = self.connect_or_replace().inspect(|(client, _)| self.offer_computer(client));
        connected.map_err(|e| {
            let e = match e {
                ConnectError::ServiceStopped(manager) => return refused_stopped(StoppedHub::Service(manager)),
                ConnectError::NoneStarted => return refused_stopped(StoppedHub::Own),
                ConnectError::Client(e) => e,
            };
            if !local {
                return Refused::by(&e, Unconnected::Failed(ConnectionFailure::of(false, &e)));
            }
            Refused::for_a_person(Unconnected::Failed(ConnectionFailure::of(true, &e)))
        })
    }

    fn lost(&self, lost: &Lost) -> Unconnected {
        let local = self.remote.is_none();
        let failure = match lost {
            Lost::Application(error) | Lost::Following(FollowError::Following(error) | FollowError::Asked(error)) => {
                ConnectionFailure::of(local, error)
            }
            Lost::CatchingUp | Lost::Unstarted(_) => ConnectionFailure::of_follow(local, lost.to_string()),
        };
        Unconnected::Failed(failure)
    }
}

fn refused_stopped(stopped: StoppedHub) -> Refused<Unconnected> {
    let failure = Unconnected::Stopped(stopped);
    if stopped.is_tried_again() { Refused::retrying(failure) } else { Refused::for_a_person(failure) }
}
