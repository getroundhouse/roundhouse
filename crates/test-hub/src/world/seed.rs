use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use client_core::{Connection, Introduction};
use hub::store::{Store, StoredSession, WorkspacePlacement};
use hub::{Clock, GhStandIn, Hub, InMemoryHub, WorkerLink, WorkerOpener};
use parking_lot::Mutex;
use protocol::client::HubStart;
use protocol::model::{
    InstanceId, Observation, ObservationKey, Observed, OwnPullRequestDetail, OwnPullRequestSaid, OwnSummary,
    PullRequestDetail, ReferenceSaid, Repo, RepoOrigin, Rev, SessionStatus, WorkspaceId,
};
use protocol::provider::WorkerEnvironment;
use protocol::worker::RepoSource;
use protocol::{Build, StampedBuild};

use super::attachments::seed_attachments;
use super::types::{BUILD, BUILD_NUMBER, NOW_MS, World, default_claude};
use super::wire_setup::{build_wire_rules, pairing_stand_in, pull_request_observations};
use crate::pipe::byte_pipe;
use crate::runtime;
use crate::wire::{Asked, Following, WireRules};
use crate::worker::{WorkerConfig, WorkerHandle, WorktreeFilesState, spawn_worker, summary_of_diff};

/// A running real in-memory `hub::Hub` paired with stand-in workers and an in-memory client pipe.
pub struct TestHub {
    hub: Arc<Hub>,
    clock: Clock,
    wire: WireRules,
    workers: Arc<Mutex<HashMap<WorkspaceId, WorkerHandle>>>,
}

impl TestHub {
    /// Starts a real in-memory [`Hub`] seeded with `world` and attaches in-memory stand-in workers.
    #[expect(clippy::needless_pass_by_value, reason = "consumes the declarative World builder when starting the hub")]
    #[expect(clippy::unwrap_used, reason = "test harness panics loudly if a synthetic world fails to seed")]
    pub fn start(world: World) -> Self {
        let clock = Clock::fixed(NOW_MS);
        let workers: Arc<Mutex<HashMap<WorkspaceId, WorkerHandle>>> = Arc::new(Mutex::new(HashMap::new()));
        let default_files = base_files_state(&world);
        let opener = dynamic_worker_opener(Arc::clone(&workers), default_files.clone());
        let hub = Hub::in_memory(in_memory_config(&world, clock.clone(), opener)).unwrap();
        let wire = build_wire_rules(&hub, &world);

        runtime::block_on(seed_hub(&hub, &world, &default_files, &workers));
        Self { hub, clock, wire, workers }
    }

    /// Opens a greeted in-memory [`Connection`] to this hub over a cross-platform `BytePipe`.
    pub fn connect(&self, introduction: impl Into<Introduction>) -> client_core::Result<Connection> {
        let (transport, server_read, server_write) = byte_pipe();
        let hub = Arc::clone(&self.hub);
        let rules = self.wire.clone();
        runtime::handle().spawn(async move {
            crate::wire::serve(hub, rules, server_read, server_write);
        });
        let connection = Connection::over(transport)?;
        connection.hello(introduction.into())?;
        Ok(connection)
    }

    /// Returns a cloneable connect closure suitable for `desktop::app::HubSource::with_direct` and
    /// `mobile::open_window_connecting`.
    pub fn connector(
        &self,
    ) -> impl Fn(&Introduction) -> client_core::Result<Connection> + Send + Sync + Clone + 'static {
        let hub = Arc::clone(&self.hub);
        let wire = self.wire.clone();
        move |introduction: &Introduction| {
            let (transport, server_read, server_write) = byte_pipe();
            let hub = Arc::clone(&hub);
            let rules = wire.clone();
            runtime::handle().spawn(async move {
                crate::wire::serve(hub, rules, server_read, server_write);
            });
            let connection = Connection::over(transport)?;
            connection.hello(introduction.clone())?;
            Ok(connection)
        }
    }

    pub fn hub(&self) -> &Arc<Hub> {
        &self.hub
    }

    pub fn store(&self) -> &Arc<Store> {
        self.hub.store()
    }

    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    pub fn wire(&self) -> &WireRules {
        &self.wire
    }

    pub fn asked(&self) -> Asked {
        self.wire.asked.clone()
    }

    pub fn following(&self) -> Following {
        self.wire.following.clone()
    }

    pub fn worker(&self, workspace_id: &WorkspaceId) -> Option<WorkerHandle> {
        self.workers.lock().get(workspace_id).cloned()
    }
}

#[expect(clippy::unwrap_used, reason = "BUILD and HubBuild versions are valid stamped build labels")]
fn in_memory_config(world: &World, clock: Clock, opener: WorkerOpener) -> InMemoryHub {
    let (version, number, on_demand) =
        world.hub.map_or((BUILD, BUILD_NUMBER, false), |h| (h.version, h.number, h.on_demand));
    let build = Build::from(StampedBuild::new(version, number).unwrap());
    let start = if on_demand { HubStart::OnDemand } else { HubStart::ByHand };
    let agents = world.agents.clone().unwrap_or_else(|| vec![default_claude()]);
    let gh = GhStandIn {
        taken_out: Err("gh isn't configured in this test world".into()),
        as_agents: Err("gh isn't configured in this test world".into()),
        renewed: None,
    };
    InMemoryHub {
        build,
        clock,
        agents,
        start,
        gh,
        pairing: pairing_stand_in(),
        worker_opener: Some(opener),
        ..InMemoryHub::default()
    }
}

fn base_files_state(world: &World) -> WorktreeFilesState {
    WorktreeFilesState {
        worktree: world.worktree.clone(),
        worktree_folders: world.worktree_folders.clone(),
        worktree_files: world.worktree_files.clone(),
        worktree_texts: world.worktree_texts.clone(),
        worktree_videos: world.worktree_videos.clone(),
        base_files: world.base_files.clone(),
        diff: None,
        setup_log: String::new(),
        worker_reads: None,
    }
}

fn dynamic_worker_opener(
    workers: Arc<Mutex<HashMap<WorkspaceId, WorkerHandle>>>,
    default_files: WorktreeFilesState,
) -> WorkerOpener {
    Arc::new(move |hub, workspace_id, instance_id| {
        let (link, end) = hub.open_in_memory_worker(workspace_id.clone(), instance_id)?;
        let handle = spawn_worker(end, WorkerConfig { files: default_files.clone(), ..WorkerConfig::default() });
        workers.lock().insert(workspace_id, handle);
        Ok(link)
    })
}

async fn seed_hub(
    hub: &Arc<Hub>,
    world: &World,
    default_files: &WorktreeFilesState,
    workers: &Mutex<HashMap<WorkspaceId, WorkerHandle>>,
) {
    seed_core_records(hub, world);
    seed_accounts_and_integrations(hub, world).await;
    seed_observations_and_github_cache(hub, world).await;
    let links = attach_workers_and_terminals(hub, world, default_files, workers).await;
    seed_live_sessions(hub, world, &links).await;
}

#[expect(clippy::unwrap_used, reason = "seeding in-memory SQLite fixtures panics loudly on failure")]
fn seed_core_records(hub: &Hub, world: &World) {
    let store = hub.store();
    let repos_by_id: HashMap<_, _> = world.repos.iter().map(|r| (r.id.clone(), r)).collect();
    for repo in &world.repos {
        store.seed_repo(repo).unwrap();
    }
    for workspace in &world.workspaces {
        let placement = placement_for(repos_by_id.get(&workspace.repo_id).copied());
        store.insert_workspace(workspace, &placement, None).unwrap();
    }
    for session in &world.sessions {
        let initial = protocol::model::Session { last_seq: protocol::model::Seq::default(), ..session.clone() };
        let stored = StoredSession { session: initial, agent_session_id: None, agent_opened: false };
        store.insert_session(&stored, None).unwrap();
        if let Some(events) = world.logs.get(&session.id)
            && !events.is_empty()
        {
            let pairs: Vec<_> = events.iter().map(|e| (e.ts_ms, e.body.clone())).collect();
            store.seed_events(&session.id, &pairs).unwrap();
        }
    }
    for proposals in world.proposals.values() {
        for proposal in proposals {
            store.seed_proposal(proposal).unwrap();
        }
    }
    for comments in world.comments.values() {
        for comment in comments {
            store.add_comment(comment, None).unwrap();
        }
    }
    for (session_id, heard) in &world.replies_heard {
        for reply in heard {
            store.keep_reply_heard(session_id, &reply.message, reply.ending, reply.settled_by).unwrap();
        }
    }
    if let Some(draft) = &world.new_workspace_draft {
        store.seed_new_workspace_draft(draft).unwrap();
    }
    seed_attachments(hub, world);
}

#[expect(clippy::unwrap_used, reason = "seeding in-memory test fixtures panics loudly on failure")]
async fn seed_accounts_and_integrations(hub: &Hub, world: &World) {
    for account in &world.accounts {
        hub.seed_account(account, None).unwrap();
    }
    for default in &world.account_defaults {
        hub.seed_account_default(default).unwrap();
    }
    for account in &world.github_accounts {
        hub.seed_github_account(account, None).unwrap();
    }
    for app in &world.github_apps {
        hub.seed_github_app(app).unwrap();
    }
    for sign_in in &world.github_sign_ins {
        hub.seed_github_sign_in(sign_in).unwrap();
    }
    if let Some(settings) = &world.github {
        hub.seed_github_settings(settings).unwrap();
    }
    let any_scoped = world.repos.iter().any(|r| r.tool_servers.is_some());
    for server in &world.tool_servers {
        let projects = any_scoped.then(|| {
            world
                .repos
                .iter()
                .filter(|r| r.tool_servers.as_ref().is_some_and(|set| set.contains(&server.id)))
                .map(|r| r.id.clone())
                .collect::<Vec<_>>()
        });
        hub.seed_tool_server(server, projects.as_deref()).unwrap();
    }
    for list in &world.model_lists {
        let catalog = world.observations.iter().rev().find_map(|obs| match obs {
            Observation::ModelCatalog {
                list: key,
                catalog: Observed::AsOf { value, .. } | Observed::Current { value },
                ..
            } if key == &list.key => Some(value.clone()),
            _ => None,
        });
        hub.seed_model_list(list.clone(), catalog, false).await.unwrap();
    }
    if let Some(update) = &world.hub_update {
        hub.seed_hub_update(update.clone(), false).await.unwrap();
    }
}

#[expect(clippy::unwrap_used, reason = "seeding observations in memory panics loudly on failure")]
async fn seed_observations_and_github_cache(hub: &Hub, world: &World) {
    let explicit_keys: HashSet<ObservationKey> = world.observations.iter().map(Observation::key).collect();
    for (workspace_id, diff) in &world.diffs {
        let key = ObservationKey::WorkspaceChanges { workspace_id: workspace_id.clone() };
        if !explicit_keys.contains(&key) {
            let obs = Observation::WorkspaceChanges {
                workspace_id: workspace_id.clone(),
                changes: Observed::Current { value: summary_of_diff(diff) },
                rev: Rev::default(),
            };
            hub.seed_observation(obs, false).await.unwrap();
        }
    }
    for (workspace_id, own, unseen) in pull_request_observations(world) {
        if own.is_some() || unseen.is_none() {
            let pr = Observation::WorkspacePullRequest {
                workspace_id: workspace_id.clone(),
                pull_request: Observed::Current {
                    value: OwnPullRequestSaid { pull_request: own.as_ref().map(OwnSummary::of) },
                },
                rev: Rev::default(),
            };
            let detail = Observation::WorkspacePullRequestDetail {
                workspace_id: workspace_id.clone(),
                detail: Observed::Current {
                    value: OwnPullRequestDetail {
                        pull_request: own.as_ref().map(|p| PullRequestDetail::of(&p.pull_request)),
                    },
                },
                rev: Rev::default(),
            };
            hub.seed_observation(pr, false).await.unwrap();
            hub.seed_observation(detail, false).await.unwrap();
        }
        if let Some(unseen) = unseen {
            let obs = Observation::WorkspaceRepositoryUnseen {
                workspace_id,
                unseen: Observed::Current { value: Some(unseen) },
                rev: Rev::default(),
            };
            hub.seed_observation(obs, false).await.unwrap();
        }
    }
    for reference in &world.github_says.references {
        if let Some(ask) = reference.asked() {
            hub.seed_github_cache_summary(&ask.repository, ask.number, Some(reference.clone()), NOW_MS);
            if let Some(said) = ReferenceSaid::of(Some(reference)) {
                let obs = Observation::Reference {
                    reference: ask,
                    said: Observed::Current { value: said },
                    rev: Rev::default(),
                };
                hub.seed_observation(obs, false).await.unwrap();
            }
        }
    }
    for observation in &world.observations {
        hub.seed_observation(observation.clone(), false).await.unwrap();
    }
}

#[expect(clippy::unwrap_used, reason = "attaching in-memory workers and seeding terminals panics loudly on failure")]
async fn attach_workers_and_terminals(
    hub: &Arc<Hub>,
    world: &World,
    default_files: &WorktreeFilesState,
    workers: &Mutex<HashMap<WorkspaceId, WorkerHandle>>,
) -> HashMap<WorkspaceId, Arc<WorkerLink>> {
    let mut links = HashMap::new();
    for workspace in &world.workspaces {
        let (link, end) = hub
            .attach_in_memory_worker(workspace.id.clone(), InstanceId::from(workspace.instance_id.as_str()))
            .await
            .unwrap();
        let mut files = default_files.clone();
        files.diff = world.diffs.get(&workspace.id).cloned();
        files.setup_log = world.setup_logs.get(&workspace.id).cloned().unwrap_or_default();
        files.worker_reads = world.worker_reads.get(&workspace.id).cloned();

        let seeded_terminals: Vec<_> = world
            .terminals
            .iter()
            .filter(|(t, _)| t.workspace_id == workspace.id)
            .map(|(t, shows)| (t.id.clone(), t.opened_at_ms, shows.clone()))
            .collect();
        let initial_agents = world
            .sessions
            .iter()
            .filter(|s| s.workspace_id == workspace.id)
            .filter_map(|s| s.agent_capabilities.as_ref().map(|caps| (s.id.clone(), caps.run)))
            .collect();
        let handle = spawn_worker(end, WorkerConfig { files, seeded_terminals, initial_agents, branches: None });
        workers.lock().insert(workspace.id.clone(), handle);
        links.insert(workspace.id.clone(), link);
    }
    for (terminal, _) in &world.terminals {
        if let Some(link) = links.get(&terminal.workspace_id) {
            hub.seed_terminal(terminal.clone(), link, false).await.unwrap();
        }
    }
    links
}

#[expect(clippy::unwrap_used, reason = "seeding live sessions panics loudly on failure")]
async fn seed_live_sessions(hub: &Arc<Hub>, world: &World, links: &HashMap<WorkspaceId, Arc<WorkerLink>>) {
    for session in &world.sessions {
        let tail = world.tails.get(&session.id).cloned();
        let run = session.agent_capabilities.as_ref().map(|caps| caps.run);
        if session.status != SessionStatus::Idle || run.is_some() || tail.is_some() {
            let link = links.get(&session.workspace_id).map(Arc::as_ref);
            hub.seed_session_live(&session.id, link, run, tail).await.unwrap();
        }
    }
}

fn placement_for(repo: Option<&Repo>) -> WorkspacePlacement {
    match repo.map(|r| &r.origin) {
        Some(RepoOrigin::Checkout { path } | RepoOrigin::Linked { path, .. }) => {
            WorkspacePlacement::local_checkout(path)
        }
        Some(RepoOrigin::Remote { url }) => WorkspacePlacement {
            source: RepoSource::Clone { url: url.as_str().to_string() },
            environment: WorkerEnvironment::HUB_MACHINE,
        },
        Some(RepoOrigin::Unknown) | None => WorkspacePlacement::local_checkout("/repo"),
    }
}
