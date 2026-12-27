use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use github::{Github, GithubConfig};
use hub_public::{Issuer, PublicEntrance};
use process::Environment;
use protocol::Build;
use protocol::client::HubStart;
use protocol::client::machines::MacHubStart;
use protocol::model::{ApprovalId, WorkspaceId};
use protocol::paths::{LOOPBACK_WORKER_ADDRESS_FILE, Paths};
use providers::Provider;
use providers::local::{LocalConfig, LocalProvider};
use tokio::task::JoinSet;
use tracing::{info, warn};

use super::public_entrance::relays_for_gateway;
use super::shutdown::{Serving, asked_to_go, shut_down};
use crate::browser_sessions::BrowserBuilds;
use crate::error::HubError;
use crate::hub::{AgentOffer, Hub, HubDirs, LeftAtWork, UpdateFeed};
use crate::incoming::{Endpoint, Endpoints};
use crate::machine_environment::{LoginShell, MachineEnvironment};
use crate::provider_set::{Making, ProviderSet};
use crate::published_providers::{ProviderChannel, PublishedProviders};
use crate::published_workers::{PublishedWorkers, ReleasedHubs};
use crate::remote::machine::PermissionCheck;
use crate::session::Progress;
use crate::store::{Move, RecordedInstance, Store, StoreError, cancelled_approval};
use crate::terminate::Terminate;
use crate::timers::Timers;
use crate::watchers::Watchers;

pub struct HubConfig {
    pub metrics: Option<super::ProcessMetrics>,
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
    /// Which app macOS holds its agents' permissions for. `None` on another system, and for a hub run by hand, whose
    /// agents have what the terminal has.
    pub mac_start: Option<MacHubStart>,
    /// A kind with none is one the hub doesn't run.
    pub agents: Vec<AgentOffer>,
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

/// Settle work only the previous hub could finish before reconnecting workers or serving clients.
pub(super) fn recover(store: &Store) -> Result<LeftHalfDone, StoreError> {
    withdraw_hub_requests(store)?;
    end_unfinished_commands(store)?;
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

/// The previous hub held the waiters for its requests in memory. A surviving worker can still take
/// answers to the requests its agents made.
fn withdraw_hub_requests(store: &Store) -> Result<(), StoreError> {
    for id in store.sessions_with_approvals()? {
        let open = store.open_approvals(&id)?;
        if !open.iter().any(ApprovalId::is_the_hubs) {
            continue;
        }
        let session = store.get_session(&id)?.session;
        let mut progress = Progress::recorded(&session, &open, None, Vec::new(), None);
        for request in open.into_iter().filter(ApprovalId::is_the_hubs) {
            progress.record_in(store, &id, cancelled_approval(request))?;
        }
    }
    Ok(())
}

/// The previous hub was the only one watching them. One an agent asks about again goes on from here.
fn end_unfinished_commands(store: &Store) -> Result<(), StoreError> {
    for (id, ended) in store.ends_of_unfinished_commands()? {
        let (session, open) = (store.get_session(&id)?.session, store.open_approvals(&id)?);
        Progress::recorded(&session, &open, None, Vec::new(), None).record_in(store, &id, ended)?;
    }
    Ok(())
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
    let deadline = tokio::time::Instant::now() + LOCK_LOOK_AGAIN_FOR;
    loop {
        match lock_file.try_lock() {
            Ok(()) => {
                lock_file.set_len(0).map_err(|e| HubError::io("writing the hub lock", e))?;
                (&lock_file)
                    .write_all(std::process::id().to_string().as_bytes())
                    .map_err(|e| HubError::io("writing the hub lock", e))?;
                return Ok(lock_file);
            }
            Err(std::fs::TryLockError::WouldBlock) if tokio::time::Instant::now() < deadline => {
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
    config: &HubConfig,
    machine: &MachineEnvironment,
    store: &Arc<Store>,
) -> Result<ProviderSet, HubError> {
    let paths = &config.paths;
    let workspaces = std::path::absolute(&paths.workspaces_root)
        .map_err(|e| HubError::io("finding the default workspace folder", e))?;
    store.local_defaults(&workspaces).map_err(HubError::OpenDatabase)?;
    let storage = store.clone();
    let legacy = paths.clones_dir.clone();
    let local: Arc<dyn Provider> = Arc::new(
        LocalProvider::new(LocalConfig {
            worker_exe: config.worker_exe.clone(),
            instances_dir: paths.instances_dir.clone(),
            workspaces_root: paths.workspaces_root.clone(),
            clones_dir: paths.clones_dir.clone(),
            worker_logs_dir: paths.worker_logs_dir.clone(),
            environment: machine.given(),
            dials: true,
            hub_address_file: Some(paths.data_dir.join(protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE)),
        })
        .with_storage(Arc::new(move |id| crate::local_storage::for_worker(&storage, id, &legacy))),
    );
    let hub_id = store.hub_id().map_err(HubError::OpenDatabase)?;
    let channel = ProviderChannel::for_hub(config.start, store, &paths.data_dir);
    let fetched = PublishedProviders::new(
        config.released_hubs.clone(),
        update_feed::HUB_CHANNEL,
        paths.providers_dir.clone(),
        channel,
    );
    let making = Making {
        hub_id,
        build: config.build,
        protocol: crate::provider_link::Protocol::One,
        provider_hello_within: config.timers.provider_hello_within,
        environment: machine.given(),
        workers: Arc::new(PublishedWorkers::of_build(config.released_hubs.clone(), config.build)),
        providers: Arc::new(fetched),
    };
    let providers =
        ProviderSet::load(local, &paths.providers, making, store.as_ref()).map_err(HubError::OpenDatabase)?;
    // Before any client reads the settings, so none is told of the providers an earlier run had.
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
    let HubConfig { paths, shell, home, worker_exe, path, .. } = &config;
    private_files::create_dir_all(&paths.data_dir)
        .map_err(|e| HubError::io(format!("creating {}", paths.data_dir.display()), e))?;
    let lock_file = take_lock(paths).await?;

    let store = open_store(paths)?;
    let lock = HubLock { store: store.clone(), _lock: lock_file };
    let unfinished = recover(&store).map_err(HubError::Recover)?;
    let left_at_work = LeftAtWork::read(&store).map_err(HubError::Recover)?;
    let settings = store.preferences().map_err(HubError::OpenDatabase)?;

    // Before anything the hub starts, a provider's program or a worker it carries on with, so none waits on a slow
    // profile within its own time limit.
    let machine = read_machine_environment(shell.as_deref(), home.as_deref(), worker_exe, path.as_deref()).await;
    let providers = load_providers(&config, &machine, &store)?;
    let permissions = config.mac_start.map(|started| PermissionCheck { started, checker: worker_exe.clone() });
    let HubConfig {
        build, paths, start, agents, timers, github, update_feed, relays, watchers, endpoint_ports, ..
    } = config;
    let browser = config.browser_builds.kept_in(paths.browser_dir.clone());
    let github = Github::new(github);
    let gateway_relays = relays_for_gateway(&relays);
    let endpoints =
        Arc::new(Endpoints::new(&paths.data_dir, &paths.authorized_clients, relays, endpoint_ports, store.clone()));
    let dirs = HubDirs { browser, ..HubDirs::of(&paths) };
    let hub = Hub::new(build, store, dirs, &endpoints, providers, github, machine, agents, start, &timers);
    let hub = Arc::new(hub.checking_permissions(permissions).reached_through(gateway_relays));
    if let Some(metrics) = config.metrics {
        metrics.observe(&hub);
    }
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
    let public_entrance =
        PublicEntrance::start(&paths.data_dir, hub.public_address.clone(), Arc::new(Issuer::in_dir(&paths.data_dir)));
    let watching_github_logins = watchers.github_logins.then(|| tokio::spawn(hub.clone().watch_github_logins()));
    let mut terminate = Terminate::listen().map_err(|e| HubError::io("listening for a signal to stop", e))?;
    let signalled = asked_to_go(&hub, &mut terminate, stops_with).await;
    let state = Serving { accept, tasks: serving, public_entrance, github_logins: watching_github_logins, awake };
    Ok(shut_down(&hub, &endpoints, lock, state, signalled).await)
}

/// Binds the hub's loopback endpoint, which the clients on its machine dial, and serves every client either endpoint
/// admits by its key. It's the only way a client reaches the hub, so a hub that can't bind it doesn't start.
async fn serve_clients_that_dial(
    hub: &Arc<Hub>,
    endpoints: &Endpoints,
) -> Result<tokio::task::JoinHandle<()>, HubError> {
    let failed = |why: String| HubError::io("binding the endpoint clients dial", std::io::Error::other(why));
    endpoints.listen(Endpoint::Loopback).await.map_err(|e| failed(e.message))?;
    endpoints.serve_clients(hub.clone()).ok_or_else(|| failed("its clients were already being served".to_string()))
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
    if watchers.model_catalog {
        serving.spawn(Arc::clone(hub).watch_model_catalogs());
    }
    serving.spawn(Arc::clone(hub).look_for_updates());
    serving.spawn(Arc::clone(hub).update_by_itself());
    serving.spawn(Arc::clone(hub).keep_search_warm());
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

fn open_store(paths: &Paths) -> Result<Arc<Store>, HubError> {
    // Made here so it has its mode before SQLite opens it, which gives its -wal and -shm files the same one.
    private_files::file_options()
        .create(true)
        .append(true)
        .open(&paths.database)
        .map_err(|e| HubError::io(format!("creating {}", paths.database.display()), e))?;
    Ok(Arc::new(Store::open(&paths.database, &paths.backups_dir).map_err(HubError::OpenDatabase)?))
}
