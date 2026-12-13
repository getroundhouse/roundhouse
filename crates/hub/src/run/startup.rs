use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use github::{Github, GithubConfig};
use process::Environment;
use protocol::Build;
use protocol::client::HubStart;
use protocol::model::{AgentDescription, WorkspaceId};
use protocol::paths::{LOOPBACK_WORKER_ADDRESS_FILE, Paths};
use providers::Provider;
use providers::local::{LocalConfig, LocalProvider};
use tokio::task::JoinSet;
use tracing::{info, warn};

use crate::browser_sessions::{BrowserBuilds, HubBrowser};
use crate::error::HubError;
use crate::hub::{Hub, HubDirs, LeftAtWork, UpdateFeed};
use crate::machine_environment::{LoginShell, MachineEnvironment};
use crate::provider_set::{Making, ProviderSet};
use crate::published_providers::PublishedProviders;
use crate::published_workers::{PublishedWorkers, ReleasedHubs};
use crate::store::{Move, RecordedInstance, Store, StoreError};
use crate::terminate::Terminate;
use crate::timers::Timers;
use crate::watchers::Watchers;
use crate::worker_dial::{Endpoint, Endpoints};

pub struct HubConfig {
    pub build: Build,
    /// Which relays the endpoint that workers dial uses.
    pub relays: hub_endpoint::Relays,
    /// Where they have no relays. A test's hub is given ports apart from every other hub's.
    pub endpoint_ports: crate::EndpointPorts,
    pub paths: Paths,
    /// The login shell runs it too, to print the environment the profile gives.
    pub worker_exe: PathBuf,
    /// `None` for none to ask.
    pub shell: Option<String>,
    /// Where the login shell starts.
    pub home: Option<PathBuf>,
    pub path: Option<String>,
    /// How it was started, which its status says, so a client knows whether it may restart it.
    pub start: HubStart,
    /// A kind with none is one the hub doesn't run.
    pub agents: Vec<AgentDescription>,
    pub timers: Timers,
    /// Only a test's daemon leaves unrelated watchers off, so they don't race a test that isn't about them.
    pub watchers: Watchers,
    /// For a hub installed as a service. `None` for any other hub, which updates as whoever runs it says.
    pub update_feed: Option<UpdateFeed>,
    /// Where a release's hub reads which workers its release published, for machines of another kind than the one it
    /// runs on, however it was started.
    pub released_hubs: ReleasedHubs,
    /// Given, so a hub can be pointed at a stand-in.
    pub github: GithubConfig,
    /// Given, so a test's hub reads a listing the test serves, and never Google's.
    pub browser_builds: BrowserBuilds,
}

pub(super) struct LeftHalfDone {
    /// Destroyed before anything new is made.
    pub(super) instances: Vec<RecordedInstance>,
    /// Stay recorded as that until each is settled.
    pub(super) moves: Vec<(WorkspaceId, Move)>,
}

/// Setups that were running, sign-ins with GitHub left waiting, and workspaces half-made, which only the last run could
/// finish. What it left at work, the hub carries on with as it starts.
pub(super) fn recover(store: &Store) -> Result<LeftHalfDone, StoreError> {
    store.fail_interrupted_setups()?;
    store.end_waiting_github_sign_ins()?;
    let moves = store.moves_left()?;
    for workspace in store.take_unfinished_workspaces()? {
        warn!(
            name: "workspace.half_made_discarded",
            workspace_id = %workspace.id,
            "Discarding a workspace left half-made by the last run"
        );
    }
    Ok(LeftHalfDone { instances: store.take_unfinished_instances()?, moves })
}

/// Letting go of it stops the store writing first, since a new hub can take the lock at once and copy and migrate the
/// database while what this hub started still runs. Letting go waits for a write under way.
pub(super) struct HubLock {
    pub(super) store: Arc<Store>,
    /// Let go of once [`Drop::drop`] has run, as a field is.
    pub(super) _lock: std::fs::File,
}

impl Drop for HubLock {
    fn drop(&mut self) {
        self.store.stop_writing();
    }
}

/// A client checking for a hub takes a shared lock for a moment, and a dying hub's lock can linger while the system
/// closes its files.
const LOCK_LOOK_AGAIN_FOR: Duration = Duration::from_millis(500);

/// Then forgets where the last hub's loopback endpoint was. A client dials by the address file as soon as it finds the
/// lock held, so with the last hub's file it would dial an address nobody listens at until this hub binds its endpoint,
/// and wait out a handshake that's lost. With no file, it looks for the hub again a moment later.
pub(super) async fn take_lock(paths: &Paths) -> Result<std::fs::File, HubError> {
    let lock = take_lock_at(&paths.lock).await?;
    let address_file = paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE);
    if let Err(e) = std::fs::remove_file(&address_file)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        warn!(name: "endpoint.last_address_kept", error = %e, "Couldn't remove where the last hub's loopback endpoint was");
    }
    Ok(lock)
}

/// Retries for [`LOCK_LOOK_AGAIN_FOR`] if it's held. The process ID it writes is how a client tells this hub from the
/// next hub, which the app starts as soon as it finds one gone. Not truncated as it's opened, so a hub that's refused
/// leaves the first hub's ID there.
#[expect(
    clippy::disallowed_methods,
    reason = "the pace a held hub lock is looked at again, in case a client is probing it or a dying hub is releasing it"
)]
pub(super) async fn take_lock_at(lock_path: &Path) -> Result<std::fs::File, HubError> {
    use std::io::Write as _;
    let lock_file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path)
        .map_err(|e| HubError::io("opening the hub lock", e))?;
    let deadline = Instant::now() + LOCK_LOOK_AGAIN_FOR;
    loop {
        match lock_file.try_lock() {
            Ok(()) => {
                lock_file.set_len(0).map_err(|e| HubError::io("writing the hub lock", e))?;
                (&lock_file)
                    .write_all(std::process::id().to_string().as_bytes())
                    .map_err(|e| HubError::io("writing the hub lock", e))?;
                return Ok(lock_file);
            }
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(HubError::AlreadyRunning(lock_path.display().to_string()));
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(HubError::io("locking the hub lock", e)),
        }
    }
}

fn load_providers(
    build: Build,
    paths: &Paths,
    worker_exe: PathBuf,
    machine: &MachineEnvironment,
    store: &Store,
    timers: &Timers,
    released_hubs: ReleasedHubs,
) -> Result<ProviderSet, HubError> {
    let local: Arc<dyn Provider> = Arc::new(LocalProvider::new(LocalConfig {
        worker_exe,
        instances_dir: paths.instances_dir.clone(),
        workspaces_root: paths.workspaces_root.clone(),
        clones_dir: paths.clones_dir.clone(),
        worker_logs_dir: paths.worker_logs_dir.clone(),
        environment: machine.given(),
        dials: true,
        hub_address_file: Some(paths.data_dir.join(protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE)),
    }));
    let hub_id = store.hub_id().map_err(HubError::OpenDatabase)?;
    let fetched = PublishedProviders::new(released_hubs.clone(), update_feed::HUB_CHANNEL, paths.providers_dir.clone());
    let making = Making {
        hub_id: &hub_id,
        build,
        provider_hello_within: timers.provider_hello_within,
        machine,
        workers: &Arc::new(PublishedWorkers::of_build(released_hubs, build)),
        providers: &Arc::new(fetched),
    };
    let providers = ProviderSet::load(local, &paths.providers, &making);
    // Before any client reads the settings, so none is told of the providers an earlier run had.
    let (left, set_up) = (providers.left_to_machine(), providers.set_up_github());
    store.record_github_providers(&left, &set_up).map_err(HubError::OpenDatabase)?;
    Ok(providers)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// It stopped its workers, and their agents with them.
    Stopped,
    /// It left its workers running for the next hub, which whatever started this one starts.
    Restarting,
}

/// Says whether another hub is to start. Fails if another hub is using these paths.
pub async fn run(config: HubConfig, stops_with: impl Future<Output = ()>) -> Result<Ended, HubError> {
    let (update_feed, relays, watchers) = (config.update_feed, config.relays, config.watchers);
    let released_hubs = config.released_hubs;
    let (endpoint_ports, browser_builds) = (config.endpoint_ports, config.browser_builds);
    let HubConfig { build, paths, worker_exe, shell, home, path, start, agents, timers, github, .. } = config;
    let browser = browser_builds.kept_in(paths.browser_dir.clone());
    private_files::create_dir_all(&paths.data_dir)
        .map_err(|e| HubError::io(format!("creating {}", paths.data_dir.display()), e))?;
    let lock_file = take_lock(&paths).await?;

    let store = open_store(&paths, HubBrowser::of(browser.as_ref()))?;
    let lock = HubLock { store: store.clone(), _lock: lock_file };
    let unfinished = recover(&store).map_err(HubError::Recover)?;
    let left_at_work = LeftAtWork::read(&store).map_err(HubError::Recover)?;
    let settings = store.hub_settings().map_err(HubError::OpenDatabase)?;

    // Before anything the hub starts, a provider's program or a worker it carries on with, so none waits on a slow
    // profile within its own time limit.
    let machine = read_machine_environment(shell.as_deref(), home.as_deref(), &worker_exe, path.as_deref()).await;
    let providers = load_providers(build, &paths, worker_exe, &machine, &store, &timers, released_hubs)?;
    let github = Github::new(github);
    let endpoints =
        Arc::new(Endpoints::new(&paths.data_dir, &paths.authorized_clients, relays, endpoint_ports, store.clone()));
    let dirs = HubDirs { browser, ..HubDirs::of(&paths) };
    let hub = Arc::new(Hub::new(build, store, dirs, &endpoints, providers, github, machine, agents, start, timers));
    hub.publish_providers().await;
    // Before any client is served, so none is told the hub doesn't read the feed while it's starting to.
    read_update_feed(&hub, update_feed, build, &paths);
    // Before clients are served, so none is told the hub holds a login whose token is gone.
    hub.tidy_logins().await;
    // Before carrying on with the agents an earlier hub left, since what they asked meanwhile comes in as soon as
    // their workers are connected again, and is answered as the settings say.
    hub.carry_out(&settings);
    // Before carrying on listens for workers, since one asks again what the last hub didn't answer, and a start's files
    // are written before it's recorded.
    hub.tidy_start_files().await;
    hub.carry_on(left_at_work).await;
    hub.tidy_draft_files().await;
    let awake = hub.keep_awake();
    hub.start_queues().await;
    // What the hub does by itself while it serves, each ended where it is as it stops, since what any would do is done
    // again as the next hub starts. Telling of what workers are sent comes before any client is served, here or paired,
    // so each hears every change after the records it lists.
    let mut serving = JoinSet::new();
    serving.spawn(hub.tell_of_what_workers_are_sent());
    hub.listen_if_paired().await;

    let accept = serve_clients_that_dial(&hub, &endpoints).await?;
    info!(name: "hub.listening", pid = std::process::id(), "Hub listening");
    tokio::spawn(hub.clone().settle_providers(unfinished.instances));
    tokio::spawn(hub.clone().settle_moves(unfinished.moves));
    tokio::spawn(hub.clone().carry_on_starts());

    watch_while_serving(&hub, watchers, &mut serving);
    let watching_github_logins = watchers.github_logins.then(|| tokio::spawn(hub.clone().watch_github_logins()));
    let mut terminate = Terminate::listen().map_err(|e| HubError::io("listening for a signal to stop", e))?;
    let signalled = asked_to_go(&hub, &mut terminate, stops_with).await;
    accept.abort();
    serving.abort_all();
    hub.stop_jobs();
    hub.browser.stop().await;
    // Before the lock goes, so what a renewal under way is given is written before the next hub can start.
    tokio::join!(
        stop_github_logins(&hub, watching_github_logins),
        hub.stop_renewing_plans(),
        hub.stop_renewing_tool_sign_ins()
    );
    let ended = end_workers(&hub, &endpoints, signalled).await;
    hub.shut_down_providers().await;
    if let Some(awake) = awake {
        awake.abort();
    }
    let_go(&hub, lock).await;
    info!(name: "hub.stopped", "Hub stopped");
    Ok(ended)
}

/// Binds the hub's loopback endpoint, which the clients on its machine dial, and serves every client either endpoint
/// admits by its key. It's the only way a client reaches the hub, so a hub that can't bind it doesn't start.
async fn serve_clients_that_dial(
    hub: &Arc<Hub>,
    endpoints: &Endpoints,
) -> Result<tokio::task::JoinHandle<()>, HubError> {
    let failed = |why: String| HubError::io("binding the endpoint clients dial", std::io::Error::other(why));
    endpoints.listen(Endpoint::Loopback).await.map_err(|e| failed(e.message))?;
    let arrived =
        endpoints.take_clients().ok_or_else(|| failed("its clients were already being served".to_string()))?;
    Ok(tokio::spawn(crate::server::accept_dialed_clients(hub.clone(), arrived)))
}

/// Lets go of the hub's lock once every observation the hub changed is written to the cache file, so the next hub,
/// which can take the lock at once, starts with them all.
pub(super) async fn let_go(hub: &Hub, lock: HubLock) {
    hub.observations_written().await;
    drop(lock);
}

async fn read_machine_environment(
    shell: Option<&str>,
    home: Option<&Path>,
    printer: &Path,
    path: Option<&str>,
) -> MachineEnvironment {
    // Nothing beyond the hub's own environment, which the shell inherits.
    let given = Environment::NONE;
    let login = shell.map(|shell| LoginShell { shell, home, given: &given });
    MachineEnvironment::read(login.as_ref(), printer, path).await
}

/// Stops them, with their agents, unless it was asked to restart and no signal asked it to go.
async fn end_workers(hub: &Arc<Hub>, endpoints: &Endpoints, signalled: bool) -> Ended {
    let ended = if hub.restarting() && !signalled {
        hub.leave_workers().await;
        Ended::Restarting
    } else {
        hub.stop_all_workers().await;
        Ended::Stopped
    };
    // Once they've been left or stopped, so a worker left for the next hub dials that one.
    endpoints.close().await;
    ended
}

fn watch_while_serving(hub: &Arc<Hub>, watchers: Watchers, serving: &mut JoinSet<()>) {
    if watchers.wait_deadlines {
        serving.spawn(Arc::clone(hub).watch_follow_deadlines());
    }
    if watchers.pull_requests {
        serving.spawn(Arc::clone(hub).watch_pull_requests());
    }
    serving.spawn(Arc::clone(hub).observe_github());
    // As workers read addresses and accounts change whatever it's given, since nothing of GitHub's works without it.
    serving.spawn(Arc::clone(hub).watch_repo_links(watchers.repo_links));
    if watchers.github_reach {
        // What it would record is checked again as the next hub starts.
        serving.spawn(Arc::clone(hub).watch_github_reach());
    }
    if watchers.tool_sign_ins {
        serving.spawn(Arc::clone(hub).watch_tool_sign_ins());
    }
    serving.spawn(Arc::clone(hub).look_for_updates());
}

async fn stop_github_logins(hub: &Hub, watching: Option<tokio::task::JoinHandle<()>>) {
    if let Some(watching) = watching {
        hub.stop_checking_github_logins(watching).await;
    }
}

/// Reads the update feed, if one is given and this build is a release, since a build of a commit has no version to
/// compare with the feed's.
fn read_update_feed(hub: &Hub, update_feed: Option<UpdateFeed>, build: Build, paths: &Paths) {
    match update_feed {
        Some(feed) if update_feed::is_release(build.version()) => {
            hub.updates.read_from(feed, build.version(), paths.service_builds_dir());
        }
        Some(_) => {
            info!(
                name: "hub.updates_off",
                build = build.version(),
                "Not reading the update feed, since this build isn't a release"
            );
        }
        None => {}
    }
}

/// Whoever sends a signal, such as systemd, can't say whether another hub is coming, so a signal stops the agents,
/// even once the hub was asked to restart. *Unconfirmed:* that a signal stops them.
async fn asked_to_go(hub: &Hub, terminate: &mut Terminate, stops_with: impl Future<Output = ()>) -> bool {
    tokio::select! {
        () = hub.shutdown.notified() => {
            info!(name: "hub.shutdown_requested", "Shutdown requested");
            false
        }
        _ = tokio::signal::ctrl_c() => {
            info!(name: "hub.interrupted", "Interrupted");
            true
        }
        () = terminate.asked() => {
            info!(name: "hub.terminated", "Terminated");
            true
        }
        () = stops_with => {
            info!(name: "hub.stops_with_gone", "What this hub stops with has gone");
            true
        }
    }
}

fn open_store(paths: &Paths, browser: HubBrowser) -> Result<Arc<Store>, HubError> {
    // Made here so it has its mode before SQLite opens it, which gives its -wal and -shm files the same one.
    private_files::file_options()
        .create(true)
        .append(true)
        .open(&paths.database)
        .map_err(|e| HubError::io(format!("creating {}", paths.database.display()), e))?;
    Ok(Arc::new(Store::open(&paths.database, &paths.backups_dir, browser).map_err(HubError::OpenDatabase)?))
}
