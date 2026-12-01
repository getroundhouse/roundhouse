use crate::error::HubError;
use crate::hub::{Hub, HubDirs, LeftAtWork, UpdateFeed};
use crate::listener;
use crate::listener::Listener;
use crate::machine_environment::{LoginShell, MachineEnvironment};
use crate::provider_set::ProviderSet;
use crate::store::{Move, RecordedInstance, Store, StoreError};
use crate::terminate::Terminate;
use crate::timers::Timers;
use crate::watchers::Watchers;
use github::{Github, GithubConfig};
use process::Environment;
use protocol::Build;
use protocol::client::HubStart;
use protocol::model::{AgentDescription, WorkspaceId};
use protocol::paths::Paths;
use providers::Provider;
use providers::local::{LocalConfig, LocalProvider};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::task::JoinSet;
use tracing::{info, warn};

pub struct HubConfig {
    /// Which build this hub is, which it tells clients, workers and provider adapters.
    pub build: Build,
    /// Where paired devices can reach this hub, once pairing is enabled.
    pub network_address: std::net::SocketAddr,
    /// Which relays the endpoint that workers dial uses.
    pub relays: dialing::Relays,
    /// Which ports its endpoints bind where they have no relays, which a test's hub is given apart from every other's.
    pub endpoint_ports: crate::EndpointPorts,
    pub paths: Paths,
    /// The binary that runs a worker, which the local provider starts, and which the login shell runs to print the
    /// environment the profile gives, as [`process::PRINTS_ENVIRONMENT`] asks.
    pub worker_exe: PathBuf,
    /// The user's login shell, which the hub asks for the environment their profile gives, or `None` for none to ask.
    pub shell: Option<String>,
    /// The user's home, where the login shell starts.
    pub home: Option<PathBuf>,
    /// This process's own `PATH`.
    pub path: Option<String>,
    /// What started this hub, which its status says, so a client knows whether it may restart it.
    pub start: HubStart,
    /// What each kind of agent this hub runs is called and offers, as its adapter describes it. A kind with none is one
    /// the hub doesn't run.
    pub agents: Vec<AgentDescription>,
    pub timers: Timers,
    /// Which background watchers this hub starts while it serves. [`Watchers::ALL`] in the product; only a test's
    /// daemon leaves unrelated watchers off so they don't race a test that isn't about them.
    pub watchers: Watchers,
    /// Where a hub installed as a service reads the update feed, for the release it would update to. `None` for any
    /// other hub, which updates as whoever runs it says.
    pub update_feed: Option<UpdateFeed>,
    /// Where the hub calls GitHub, and as which app it signs people in. Given rather than known
    /// here, so a hub can be pointed at a stand-in, as the hub's own tests point theirs.
    pub github: GithubConfig,
}

/// What the last run left half done, for this one to finish once it's serving.
pub(super) struct LeftHalfDone {
    /// The instances it left part way, to be destroyed, taken before anything new is made.
    pub(super) instances: Vec<RecordedInstance>,
    /// The workspaces it was archiving or restoring, which stay recorded as that until each is settled.
    pub(super) moves: Vec<(WorkspaceId, Move)>,
}

/// Clears up what the last run left half done: setups that were running, which its workers can't report on to this hub,
/// sign-ins with GitHub left waiting, which only it could ask GitHub after, and workspaces half-made. It forgets the
/// GitHub login found on each provider's machines, too, since each is asked again. Returns what's left for the
/// hub to finish once it's serving. What it left at work, the hub carries on with as it starts.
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

/// The hub's lock, once the store it keeps to this hub is open. Letting go of it stops the store writing first, for the
/// rest of this process: what this hub started can still be running until the daemon's runtime lets it go, and a new
/// hub can take the lock as soon as it's free, so a write from then on would land under the new hub as it copies the
/// database and migrates it. Letting go waits for a write under way, on whatever thread drops this, which in `run` is
/// the one `block_on` runs it on, not one of the runtime's.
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

/// How long a starting hub looks again when its lock is held before giving up with [`HubError::AlreadyRunning`].
/// A client checking whether a hub holds the lock takes a shared lock for a moment, and a dying hub's lock can linger
/// briefly while the system closes its files; a second hub started while one is really running waits this long.
const LOCK_LOOK_AGAIN_FOR: Duration = Duration::from_millis(500);

/// One hub at a time per data directory. It holds what's returned for as long as it runs, and has its process ID in it,
/// as [`take_lock_at`] says.
async fn take_lock(paths: &Paths) -> Result<std::fs::File, HubError> {
    take_lock_at(&paths.lock, &paths.socket).await
}

/// Takes the exclusive hub lock at `lock_path`, retrying briefly for [`LOCK_LOOK_AGAIN_FOR`] if it's held. Once it has it,
/// the hub empties the file and writes its process ID in it, which a client reads to tell this hub from the next, since
/// the lock alone says only that a hub runs, and the app starts the next as soon as it finds one gone. The file isn't
/// truncated as it's opened, so a hub that's refused leaves the first's ID there.
#[expect(
    clippy::disallowed_methods,
    reason = "the pace a held hub lock is looked at again, in case a client is probing it or a dying hub is releasing it"
)]
pub(super) async fn take_lock_at(lock_path: &Path, socket_path: &Path) -> Result<std::fs::File, HubError> {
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
                return Err(HubError::AlreadyRunning(socket_path.display().to_string()));
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(HubError::io("locking the hub lock", e)),
        }
    }
}

/// The local provider, whose workers run `worker_exe` and dial the hub, and the others this hub's data directory names,
/// whose adapters have as long to say hello as `timers` says.
fn load_providers(
    build: Build,
    paths: &Paths,
    worker_exe: PathBuf,
    machine: &MachineEnvironment,
    store: &Store,
    timers: &Timers,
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
    let hello_within = timers.adapter_hello_within;
    let providers = ProviderSet::load(local, &paths.providers, &hub_id, build, hello_within, machine);
    // Before any client reads the settings, so none is told of the providers an earlier run had.
    let (left, set_up) = (providers.left_to_machine(), providers.set_up_github());
    store.record_github_providers(&left, &set_up).map_err(HubError::OpenDatabase)?;
    Ok(providers)
}

/// How a hub's run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// It stopped its workers, and their agents with them.
    Stopped,
    /// It left its workers running for the next hub, which it was asked to restart for, and which whatever started
    /// this one starts.
    Restarting,
}

/// Runs until asked to stop or signalled, or until `stops_with` returns, and says whether another hub is to start. Returns an error if another hub
/// is using these paths.
pub async fn run(config: HubConfig, stops_with: impl Future<Output = ()>) -> Result<Ended, HubError> {
    let (update_feed, relays, watchers) = (config.update_feed, config.relays, config.watchers);
    let endpoint_ports = config.endpoint_ports;
    let HubConfig {
        network_address, build, paths, worker_exe, shell, home, path, start, agents, timers, github, ..
    } = config;
    private_files::create_dir_all(&paths.data_dir)
        .map_err(|e| HubError::io(format!("creating {}", paths.data_dir.display()), e))?;
    let lock_file = take_lock(&paths).await?;

    let store = open_store(&paths)?;
    let lock = HubLock { store: store.clone(), _lock: lock_file };
    let unfinished = recover(&store).map_err(HubError::Recover)?;
    let left_at_work = LeftAtWork::read(&store).map_err(HubError::Recover)?;
    let settings = store.hub_settings().map_err(HubError::OpenDatabase)?;

    // Before anything the hub starts, a provider's adapter or a worker it carries on with, so none waits on a slow
    // profile within its own time limit.
    let machine = read_machine_environment(shell.as_deref(), home.as_deref(), &worker_exe, path.as_deref()).await;
    let providers = load_providers(build, &paths, worker_exe, &machine, &store, &timers)?;
    let github = Github::new(github);
    let dirs = HubDirs { network_address, relays, endpoint_ports, ..HubDirs::of(&paths) };
    let hub = Arc::new(Hub::new(build, store, dirs, providers, github, machine, agents, start, timers));
    // Before any client is served, so none is told the hub doesn't read the feed while it's starting to.
    read_update_feed(&hub, update_feed, build);
    // Before clients are served, so none is told the hub holds a login whose token is gone.
    hub.tidy_logins().await;
    // Before carrying on with the agents an earlier hub left, since what they asked meanwhile comes in as soon as
    // their workers are connected again, and is answered as the settings say.
    hub.carry_out(&settings);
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

    // Before the socket, so a client that finds the socket finds the endpoint's address file as this hub wrote it.
    let accept_dialed = serve_clients_that_dial(&hub).await;
    // The lock is held, so nothing else is serving here.
    let listener =
        Listener::bind(&paths.socket).map_err(|e| HubError::io(format!("binding {}", paths.socket.display()), e))?;
    info!(name: "hub.listening", socket = %paths.socket.display(), pid = std::process::id(), "Hub listening");
    tokio::spawn(hub.clone().settle_providers(unfinished.instances));
    tokio::spawn(hub.clone().settle_moves(unfinished.moves));

    let accept = {
        let hub = hub.clone();
        tokio::spawn(crate::server::accept_loop(hub, listener))
    };
    watch_while_serving(&hub, watchers, &mut serving);
    let watching_github_logins = watchers.github_logins.then(|| tokio::spawn(hub.clone().watch_github_logins()));
    let mut terminate = Terminate::listen().map_err(|e| HubError::io("listening for a signal to stop", e))?;
    let signalled = asked_to_go(&hub, &mut terminate, stops_with).await;
    accept.abort();
    accept_dialed.iter().for_each(tokio::task::JoinHandle::abort);
    hub.remote.stop_listening().await;
    serving.abort_all();
    hub.stop_jobs();
    listener::unbind(&paths.socket);
    // Before the lock goes, so what a renewal under way is given is written before the next hub can start.
    tokio::join!(stop_github_logins(&hub, watching_github_logins), hub.stop_renewing_tool_sign_ins());
    let ended = end_workers(&hub, signalled).await;
    hub.shut_down_providers().await;
    if let Some(awake) = awake {
        awake.abort();
    }
    let_go(&hub, lock).await;
    info!(name: "hub.stopped", "Hub stopped");
    Ok(ended)
}

/// Binds the hub's loopback endpoint, which the clients on its machine dial, and serves every client either of its
/// endpoints admits by its key. The
/// socket serves clients as well, so a hub that can't bind it goes on without.
async fn serve_clients_that_dial(hub: &Arc<Hub>) -> Option<tokio::task::JoinHandle<()>> {
    if let Err(e) = hub.dial.listen(crate::worker_dial::Endpoint::Loopback).await {
        warn!(name: "endpoint.clients_unserved", error = %e.message, "Couldn't bind the endpoint clients dial, so only the socket serves them");
        return None;
    }
    let arrived = hub.dial.take_clients()?;
    Some(tokio::spawn(crate::server::accept_dialed_clients(hub.clone(), arrived)))
}

/// Lets go of the hub's lock once every observation the hub changed is written to the cache file, so the next hub,
/// which can take the lock at once, starts with every observation this one kept, those its workers' last reports
/// changed included.
pub(super) async fn let_go(hub: &Hub, lock: HubLock) {
    hub.observations_written().await;
    drop(lock);
}

/// What everything the hub starts on its machine is given, as `shell`, started in `home`, has it once it has read the
/// profile, with `printer`, the daemon, printing it, over the hub's own environment, whose `PATH` is `path`.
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

/// Leaves `hub`'s workers running for the next hub, if it was asked to restart and no signal asked it to go, and stops
/// them otherwise, with their agents.
async fn end_workers(hub: &Arc<Hub>, signalled: bool) -> Ended {
    let ended = if hub.restarting() && !signalled {
        hub.leave_workers().await;
        Ended::Restarting
    } else {
        hub.stop_all_workers().await;
        Ended::Stopped
    };
    // Once they've been left or stopped, so a worker left for the next hub dials that one.
    hub.dial.close().await;
    ended
}

/// What `hub` watches while it serves, each a task of `serving`: its waits' deadlines, its pull requests, what's sent
/// of GitHub as observations, its reach on GitHub, its sign-ins to tool servers, and the update feed, if it reads one.
fn watch_while_serving(hub: &Arc<Hub>, watchers: Watchers, serving: &mut JoinSet<()>) {
    if watchers.wait_deadlines {
        serving.spawn(Arc::clone(hub).watch_wait_deadlines());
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

/// Gives `hub` the update feed, if it has one and this build is a release, since a build of a commit has no version
/// to compare with the feed's.
fn read_update_feed(hub: &Hub, update_feed: Option<UpdateFeed>, build: Build) {
    match update_feed {
        Some(feed) if update_feed::is_release(build.version()) => hub.updates.read_from(feed, build.version()),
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

/// Waits until the hub is asked to go, and says whether a signal asked, or `stops_with` has returned, which no next hub
/// follows. Whoever sends a signal, such as systemd, can't say whether another hub is coming, so a signal
/// stops the agents, even once the hub was asked to restart. *Unconfirmed:* that a signal stops them.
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

fn open_store(paths: &Paths) -> Result<Arc<Store>, HubError> {
    // Made here so it has its mode before SQLite opens it, which gives its -wal and -shm files the same one.
    private_files::file_options()
        .create(true)
        .append(true)
        .open(&paths.database)
        .map_err(|e| HubError::io(format!("creating {}", paths.database.display()), e))?;
    Ok(Arc::new(Store::open(&paths.database, &paths.backups_dir).map_err(HubError::OpenDatabase)?))
}
