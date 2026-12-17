use std::collections::HashMap;
use std::sync::Arc;

use client_core::{Connection, Introduction};
use hub::store::WorkspacePlacement;
use hub::{Clock, FilesInMemory, GithubStandIn, Hub};
use parking_lot::Mutex;
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::model::{
    AttachmentId, DiffComment, FileContents, Follow, GitDiff, InstanceId, Linking, Observation, Observed,
    OwnPullRequestDetail, OwnPullRequestSaid, Project, ProjectId, Proposal, ProposalRevision, RepoOrigin, Rev,
    Subagent, Terminal, TerminalId, Workspace, WorkspaceId, WorktreeFiles,
};
use protocol::provider::WorkerEnvironment;
use protocol::terminal::TerminalSize;
use protocol::worker::RepoSource;
use test_worker::{
    ScriptedAgents, TerminalShows, WorkerHandle, WorkerReads, WorkerRegistry, WorktreeFilesState, WorktreeTexts,
    summary_of_diff,
};

use crate::builder::TestHubBuilder;
use crate::chosen::Chosen;
use crate::connections::Connections;
use crate::runtime;
use crate::stand_ins::StandIns;
use crate::wire::{Asked, CLIENT_KEY, CLIENT_NAME, Following, WireRules};

/// A running real in-memory `hub::Hub` paired with stand-in workers, live host seams, and an in-memory client pipe.
///
/// Every mutation method changes the live hub, asking it as a client would where a client can and seeding it where
/// none can, and the hub tells clients of each as it tells of the same change, so tests can configure state
/// identically before and after opening UI windows.
pub struct TestHub {
    pub(crate) hub: Arc<Hub>,
    pub(crate) clock: Clock,
    pub(crate) wire: WireRules,
    pub(crate) registry: WorkerRegistry,
    pub(crate) github_stand_in: Option<GithubStandIn>,
    pub(crate) stand_ins: StandIns,
    /// What the hub keeps in place of its files, which the harness reads and clears.
    pub(crate) files: FilesInMemory,
    pub(crate) credential_notices: tokio::task::JoinHandle<()>,
    pub(crate) connections: Connections,
    pub(crate) scripted: Mutex<Option<ScriptedAgents>>,
    pub(crate) chosen: Chosen,
    /// The bytes [`AttachmentsHandle::add`](crate::AttachmentsHandle::add) was given, for the records that name them
    /// from then on.
    pub(crate) attachment_bytes: Mutex<HashMap<AttachmentId, Vec<u8>>>,
    /// The hub's browser folder, which goes with the harness.
    pub(crate) _browser_dir: Option<tempfile::TempDir>,
}

/// Stops the hub as a hub that runs stops, and hangs up on its clients as its process ending would, so nothing it
/// started outlives it. Then fails the test if a turn it scripted broke a law of a session's log, unless the test has
/// failed already, since a panic while it unwinds would abort the run.
impl Drop for TestHub {
    fn drop(&mut self) {
        self.credential_notices.abort();
        runtime::block_on(self.hub.stop());
        let broken = self.broken_laws();
        self.connections.hang_up();
        self.wire.let_go_of_all();
        assert!(
            broken.is_empty() || std::thread::panicking(),
            "a scripted turn gave what no agent could:\n{}",
            broken.join("\n")
        );
    }
}

impl Default for TestHub {
    fn default() -> Self {
        Self::new()
    }
}

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on synthetic fixture failures")]
impl TestHub {
    /// Starts a real in-memory [`Hub`] with the default test build, fixed clock (`NOW_MS`), and Claude agent.
    #[must_use]
    pub fn new() -> Self {
        Self::builder().build()
    }

    #[must_use]
    pub fn builder() -> TestHubBuilder {
        TestHubBuilder::default()
    }

    /// Opens a greeted in-memory [`Connection`] to this hub over a cross-platform pipe.
    pub fn connect(&self, introduction: impl Into<Introduction>) -> client_core::Result<Connection> {
        self.connector()(&introduction.into())
    }

    /// Returns a cloneable connect closure suitable for `desktop::app::HubSource::with_direct` and
    /// `mobile::open_window_connecting`. Its clients dial as the harness's key, so a client that names its device is on
    /// that one.
    pub fn connector(
        &self,
    ) -> impl Fn(&Introduction) -> client_core::Result<Connection> + Send + Sync + Clone + 'static {
        self.connector_as(CLIENT_KEY)
    }

    /// As [`TestHub::connector`], whose clients dial as `key`, which the hub lists, so they're on the device `key`
    /// names, such as this Mac in a chat whose conversation is on it.
    pub fn connector_as(
        &self,
        key: &str,
    ) -> impl Fn(&Introduction) -> client_core::Result<Connection> + Send + Sync + Clone + 'static {
        let hub = Arc::clone(&self.hub);
        let wire = self.wire.clone();
        let connections = self.connections.clone();
        let key = key.to_string();
        self.files.client_list.list(&key, CLIENT_NAME);
        move |introduction: &Introduction| {
            let (transport, server_read, server_write) = connections.open(&key)?;
            let hub = Arc::clone(&hub);
            let rules = wire.clone();
            let key = key.clone();
            runtime::handle().spawn(async move {
                crate::wire::serve(hub, rules, key, server_read, server_write);
            });
            let connection = Connection::over(transport)?;
            connection.hello(introduction.clone())?;
            Ok(connection)
        }
    }

    /// Exercise migrated services on Client 7 alongside the records the app still reads through Hello.
    pub fn connector_with_seven(
        &self,
    ) -> impl Fn(&Introduction) -> client_core::Result<Connection> + Send + Sync + Clone + 'static {
        let (connect, hub) = (self.connector(), self.hub.clone());
        move |intro| {
            let connection = connect(intro)?;
            let client = hub.seven_for_test(CLIENT_KEY, runtime::handle());
            connection.use_client_seven(client, |work| Ok(runtime::schedule(work)))?;
            Ok(connection)
        }
    }

    pub fn hub(&self) -> &Arc<Hub> {
        &self.hub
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

    /// Returns the live [`WorkerHandle`] for `workspace_id`, usable both before and after the worker connects.
    pub fn worker(&self, workspace_id: &WorkspaceId) -> WorkerHandle {
        let workspace = self.hub.store().get_workspace(workspace_id).unwrap();
        self.registry.worker(&workspace.instance_id)
    }

    /// Connects the stand-in worker through its provider and returns its live [`WorkerHandle`].
    pub fn connected_worker(&self, workspace_id: &WorkspaceId) -> WorkerHandle {
        let handle = self.worker(workspace_id);
        runtime::block_on(self.hub.ensure_workspace_worker(workspace_id)).unwrap();
        handle
    }

    /// Applies `edit` to the default worktree files for future workspaces and to every workspace worker already
    /// created.
    pub fn update_all_files(&self, edit: impl FnMut(&mut WorktreeFilesState)) {
        self.registry.update_all_files(edit);
    }

    #[expect(clippy::needless_pass_by_value, reason = "owned fixture API; cloned into every workspace worker")]
    pub fn set_worktree(&self, worktree: WorktreeFiles) {
        self.update_all_files(|files| files.worktree = worktree.clone());
    }

    #[expect(clippy::needless_pass_by_value, reason = "owned fixture API; cloned into every workspace worker")]
    pub fn set_worktree_folder(&self, path: impl Into<String>, folder: WorktreeFiles) {
        let path = path.into();
        self.update_all_files(|files| {
            files.worktree_folders.insert(path.clone(), folder.clone());
        });
    }

    #[expect(clippy::needless_pass_by_value, reason = "owned fixture API; cloned into every workspace worker")]
    pub fn set_worktree_file(&self, path: impl Into<String>, contents: FileContents) {
        let path = path.into();
        self.update_all_files(|files| {
            files.worktree_files.insert(path.clone(), contents.clone());
        });
    }

    #[expect(clippy::needless_pass_by_value, reason = "owned fixture API; cloned into every workspace worker")]
    pub fn set_worktree_texts(&self, texts: WorktreeTexts) {
        self.update_all_files(|files| files.worktree_texts = texts.clone());
    }

    #[expect(clippy::needless_pass_by_value, reason = "owned fixture API; cloned into every workspace worker")]
    pub fn set_worktree_video(&self, path: impl Into<String>, bytes: Vec<u8>) {
        let path = path.into();
        self.update_all_files(|files| {
            files.worktree_videos.insert(path.clone(), bytes.clone());
        });
    }

    #[expect(clippy::needless_pass_by_value, reason = "owned fixture API; cloned into every workspace worker")]
    pub fn set_base_file(&self, path: impl Into<String>, contents: FileContents) {
        let path = path.into();
        self.update_all_files(|files| {
            files.base_files.insert(path.clone(), contents.clone());
        });
    }

    /// Sets `diff` on `workspace`'s worker and publishes the matching `WorkspaceChanges` observation.
    pub fn set_diff(&self, workspace: &WorkspaceId, diff: GitDiff) {
        let summary = summary_of_diff(&diff);
        self.worker(workspace).set_diff(diff);
        self.observe(Observation::WorkspaceChanges {
            workspace_id: workspace.clone(),
            changes: Observed::Current { value: summary },
            rev: Rev::default(),
        });
    }

    pub fn set_setup_log(&self, workspace: &WorkspaceId, log: impl Into<String>) {
        self.worker(workspace).set_setup_log(log);
    }

    pub fn set_worker_reads(&self, workspace: &WorkspaceId, reads: WorkerReads) {
        self.worker(workspace).set_worker_reads(reads);
    }

    /// Refuses `TerminalFit` on the wire so seeded terminals preserve their exact dimensions (used by gallery screens).
    pub fn keep_terminal_sizes(&self) {
        self.wire.refuse(
            |req| matches!(req, ClientRequest::TerminalFit(_)),
            ApiError::new(ErrorCode::Unsupported, "this test keeps each terminal's seeded size"),
        );
    }

    /// Adds a project whose repository has a local checkout.
    pub fn project(&self, name: &str) -> ProjectId {
        let id = self.chosen.project();
        let created_at_ms = self.chosen.time();
        let project = Project {
            archived_at_ms: None,
            id: id.clone(),
            name: name.to_string(),
            origin: RepoOrigin::Checkout { path: format!("/src/{name}") },
            link: Linking::NoAddress,
            created_at_ms,
            rev: Rev::default(),
            github_account: None,
            tool_servers: None,
            workspace_scripts: None,
            machines: std::collections::BTreeMap::new(),
            images: Vec::new(),
        };
        self.add_project(&project);
        id
    }

    fn add_project(&self, project: &Project) -> Project {
        self.hub.seed_project(project).unwrap()
    }

    pub fn update_project(&self, id: &ProjectId, edit: impl FnOnce(&mut Project)) -> Project {
        let mut project = self.hub.store().get_project(id).unwrap();
        edit(&mut project);
        self.add_project(&project)
    }

    pub fn projects(&self) -> Vec<Project> {
        self.hub.store().list_projects().unwrap()
    }

    pub fn repositories(&self) -> Vec<protocol::model::Repository> {
        self.hub.store().list_repositories().unwrap()
    }

    /// Adds a ready workspace with completed setup, and initializes its stand-in worker.
    pub fn workspace(&self, project: &ProjectId, name: &str) -> WorkspaceId {
        let (id, port_base) = self.chosen.workspace();
        let created_at_ms = self.chosen.time();
        let workspace = Workspace {
            repository_id: None,
            project_id: project.clone(),
            name: name.to_string(),
            branch: name.into(),
            base_ref: Some("origin/main".to_string()),
            path: Some(format!("/workspaces/{name}")),
            instance_id: InstanceId::from(id.as_str()),
            created_at_ms,
            user_active_at_ms: Some(created_at_ms),
            port_base,
            ..protocol::fixtures::workspace(id.as_str())
        };
        self.add_workspace(&workspace);
        id
    }

    fn add_workspace(&self, workspace: &Workspace) -> Workspace {
        let project = self.hub.store().get_project(&workspace.project_id).ok();
        let placement = placement_for(project.as_ref());
        let _ = self.registry.worker(&workspace.instance_id);
        let stored = self.hub.seed_workspace(workspace, &placement).unwrap();
        self.seed_empty_pull_request(&stored.id);
        stored
    }

    pub fn workspace_record(&self, id: &WorkspaceId) -> Workspace {
        self.hub.store().get_workspace(id).unwrap()
    }

    pub fn workspaces(&self) -> Vec<Workspace> {
        self.hub.store().list_workspaces(true).unwrap()
    }

    pub fn find_workspace(&self, name: &str) -> Option<WorkspaceId> {
        self.workspaces().into_iter().find(|w| w.name == name).map(|w| w.id)
    }

    pub fn update_workspace(&self, id: &WorkspaceId, edit: impl FnOnce(&mut Workspace)) -> Workspace {
        let mut workspace = self.hub.store().get_workspace(id).unwrap();
        edit(&mut workspace);
        runtime::block_on(self.hub.seed_workspace_update(&workspace)).unwrap()
    }

    /// Seeds a Ghostty terminal on `workspace`'s stand-in worker and registers it with the hub.
    pub fn terminal(&self, workspace: &WorkspaceId, size: TerminalSize, shows: &[u8]) -> TerminalId {
        let id = self.chosen.terminal();
        let opened_at_ms = self.chosen.time();
        let terminal = Terminal { id: id.clone(), workspace_id: workspace.clone(), opened_at_ms, rev: Rev::default() };
        self.worker(workspace).seed_terminal(id.clone(), opened_at_ms, &TerminalShows { size, bytes: shows.to_vec() });
        runtime::block_on(self.hub.seed_terminal(terminal)).unwrap();
        id
    }

    pub fn add_comment(&self, comment: &DiffComment) -> DiffComment {
        self.hub.seed_comment(comment).unwrap()
    }

    /// Seeds a single-revision proposal, or replaces an existing proposal.
    pub fn add_proposal(&self, proposal: &Proposal) -> Proposal {
        self.add_proposal_revisions(proposal, std::slice::from_ref(&proposal.current))
    }

    /// Seeds a proposal with explicit [`ProposalRevision`] history.
    pub fn add_proposal_revisions(&self, proposal: &Proposal, revisions: &[ProposalRevision]) -> Proposal {
        let made = if revisions.is_empty() { std::slice::from_ref(&proposal.current) } else { revisions };
        self.sync_proposal_attachments(&proposal.session_id, made);
        self.hub.seed_proposal(proposal, revisions).unwrap()
    }

    pub fn add_wait(&self, wait: &Follow) {
        runtime::block_on(self.hub.seed_wait(wait.clone())).unwrap();
    }

    pub fn add_subagent(&self, subagent: &Subagent) -> Subagent {
        runtime::block_on(self.hub.seed_subagent(subagent)).unwrap()
    }

    fn seed_empty_pull_request(&self, workspace_id: &WorkspaceId) {
        let pr = Observation::WorkspacePullRequest {
            workspace_id: workspace_id.clone(),
            pull_request: Observed::Current { value: OwnPullRequestSaid { pull_request: None } },
            rev: Rev::default(),
        };
        let detail = Observation::WorkspacePullRequestDetail {
            workspace_id: workspace_id.clone(),
            detail: Observed::Current { value: OwnPullRequestDetail { pull_request: None } },
            rev: Rev::default(),
        };
        self.observe(pr);
        self.observe(detail);
    }
}

fn placement_for(project: Option<&Project>) -> WorkspacePlacement {
    match project.map(|r| &r.origin) {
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
