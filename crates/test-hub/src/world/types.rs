use std::collections::HashMap;

use protocol::capability::settings::ModelCatalog;
use protocol::client::ApiError;
use protocol::client::github_repositories::GithubRepositorySeen;
use protocol::client::tool_server_saves::ToolServerSaved;
use protocol::client::tool_sign_ins::ToolSignInBegun;
use protocol::event::SessionEvent;
use protocol::fixtures::observed;
use protocol::model::{
    Account, AccountDefault, AgentDescription, AgentKind, AttachmentId, DiffComment, FileContents, GhLogin, GitDiff,
    GithubAccount, GithubApp, GithubSettings, GithubSignIn, GithubSignInStatus, HubUpdate, InstanceId, Linking,
    LoginDescription, MachineLogins, ModelList, ModelListKey, ModelLookup, NewWorkspaceDraft, Observation,
    ObservationKey, OwnPullRequest, PORTS_PER_WORKSPACE, Proposal, Reference, ReplyHeard, Repo, RepoId, RepoOrigin,
    RepositoryUnseen, Rev, Session, SessionId, Terminal, TerminalId, ToolServer, Workspace, WorkspaceId, WorktreeFiles,
};
use protocol::tail::Tail;
use protocol::terminal::TerminalSize;

use crate::wire::{Asked, Following, HangsUp, HeldList};
use crate::worker::{TerminalShows, WorkerReads, WorktreeTexts};

/// Build version reported by a default test hub so gallery pictures stay stable across builds.
pub const BUILD: &str = "1.0.0";
pub const BUILD_NUMBER: u64 = 2;

/// 1 November 2026, at 2 PM in UTC, which gallery pictures show times in.
pub(super) const START_MS: i64 = 1_793_541_600_000;
const RECORD_GAP_MS: i64 = 60_000;
pub(super) const EVENT_GAP_MS: i64 = 1_000;
pub(super) const MINUTE_MS: i64 = 60_000;
pub const HOUR_MS: i64 = 60 * MINUTE_MS;
/// Later than any record a world makes, and on the same day, so a turn that ended says only its time.
pub const NOW_MS: i64 = START_MS + 60 * MINUTE_MS;

#[derive(Default)]
pub struct World {
    pub model_lists: Vec<ModelList>,
    pub agents: Option<Vec<AgentDescription>>,
    pub repos: Vec<Repo>,
    pub workspaces: Vec<Workspace>,
    pub sessions: Vec<Session>,
    pub(super) logs: HashMap<SessionId, Vec<SessionEvent>>,
    pub proposals: HashMap<SessionId, Vec<Proposal>>,
    pub tails: HashMap<SessionId, Tail>,
    pub replies_heard: HashMap<SessionId, Vec<ReplyHeard>>,
    pub diffs: HashMap<WorkspaceId, GitDiff>,
    pub comments: HashMap<WorkspaceId, Vec<DiffComment>>,
    pub setup_logs: HashMap<WorkspaceId, String>,
    pub github_says: GithubSays,
    pub following: Following,
    pub asked: Asked,
    pub held_list: HeldList,
    pub held_replies: HeldList,
    /// When false, long-running creation/title/comment-draft requests are held unanswered for static spinner screens;
    /// when true, every client request runs end to end through the real hub.
    pub accept_submissions: bool,
    pub new_workspace_draft: Option<NewWorkspaceDraft>,
    pub hangs_up_reading: HangsUp,
    pub attachments: HashMap<AttachmentId, Vec<u8>>,
    pub worktree: WorktreeFiles,
    pub worktree_folders: HashMap<String, WorktreeFiles>,
    pub worktree_files: HashMap<String, FileContents>,
    pub worktree_texts: WorktreeTexts,
    pub worktree_videos: HashMap<String, Vec<u8>>,
    pub base_files: HashMap<String, FileContents>,
    /// `None` for a hub of the default test build (`BUILD`, `BUILD_NUMBER`).
    pub hub: Option<HubBuild>,
    pub accounts: Vec<Account>,
    pub account_defaults: Vec<AccountDefault>,
    pub github: Option<GithubSettings>,
    pub github_accounts: Vec<GithubAccount>,
    pub github_sign_ins: Vec<GithubSignIn>,
    /// `None` fails `HubGhLogin`, as when `gh` cannot be read.
    pub hub_gh_login: Option<GhLogin>,
    /// `None` fails `HubMachineLogins`, as when machine logins cannot be read.
    pub machine_logins: Option<MachineLogins>,
    pub gh_connect_refused: Option<ApiError>,
    pub sign_in_answer: Option<GithubSignInStatus>,
    pub github_apps: Vec<GithubApp>,
    pub tool_servers: Vec<ToolServer>,
    pub tool_server_save: ToolServerSaveWorld,
    pub tool_sign_in_answer: Option<Result<ToolSignInBegun, ApiError>>,
    pub tool_server_reload_refused: Option<ApiError>,
    pub app_look_refused: Option<ApiError>,
    /// `None` refuses pairing. With no `paired_device`, `PairingWait` waits until cancelled.
    pub pairing: Option<PairingWorld>,
    pub terminals: Vec<(Terminal, TerminalShows)>,
    pub hub_update: Option<HubUpdate>,
    pub observations: Vec<Observation>,
    pub worker_reads: HashMap<WorkspaceId, WorkerReads>,
    /// Notices injected once a client follows their level, right after the level's `Listed` frame.
    pub feed: Vec<protocol::client::ObservationNotice>,
    records: i64,
}

#[derive(Default)]
pub struct GithubSays {
    pub pull_requests: HashMap<WorkspaceId, OwnPullRequest>,
    pub unseen: HashMap<WorkspaceId, RepositoryUnseen>,
    pub references: Vec<Reference>,
    pub repositories: RepositoriesSaid,
    pub adding_refused: Option<ApiError>,
}

#[derive(Clone, Debug)]
pub enum RepositoriesSaid {
    Listed(Vec<GithubRepositorySeen>),
    /// Left unanswered, as while a hub is still reading GitHub.
    Reading,
    Failed(&'static str),
}

impl Default for RepositoriesSaid {
    fn default() -> Self {
        Self::Listed(Vec::new())
    }
}

#[derive(Clone, Copy)]
pub struct PairingWorld {
    pub paired_device: Option<&'static str>,
}

#[derive(Clone, Default)]
pub enum ToolServerSaveWorld {
    #[default]
    Refused,
    Asking,
    Answers(Result<ToolServerSaved, ApiError>),
}

#[derive(Clone, Copy)]
pub struct HubBuild {
    pub version: &'static str,
    pub number: u64,
    pub on_demand: bool,
}

impl World {
    pub fn repo(&mut self, name: &str) -> RepoId {
        let id = RepoId::from(format!("repo-{}", self.repos.len() + 1));
        let created_at_ms = self.next_time();
        self.repos.push(Repo {
            id: id.clone(),
            name: name.to_string(),
            origin: RepoOrigin::Checkout { path: format!("/src/{name}") },
            link: Linking::NoAddress,
            created_at_ms,
            rev: Rev::default(),
            tool_servers: None,
        });
        id
    }

    /// Ready workspace with setup completed.
    pub fn workspace(&mut self, repo: &RepoId, name: &str) -> WorkspaceId {
        let id = WorkspaceId::from(format!("ws-{}", self.workspaces.len() + 1));
        let created_at_ms = self.next_time();
        let port_base = 4000 + PORTS_PER_WORKSPACE * u16::try_from(self.workspaces.len()).unwrap_or(0);
        self.workspaces.push(Workspace {
            repo_id: repo.clone(),
            name: name.to_string(),
            branch: name.into(),
            base_ref: Some("origin/main".to_string()),
            path: Some(format!("/workspaces/{name}")),
            instance_id: InstanceId::from(id.as_str()),
            created_at_ms,
            user_active_at_ms: Some(created_at_ms),
            port_base,
            ..protocol::fixtures::workspace(id.as_str())
        });
        id
    }

    pub fn terminal(&mut self, workspace: &WorkspaceId, size: TerminalSize, shows: &[u8]) -> TerminalId {
        let id = TerminalId::from(format!("term-{}", self.terminals.len() + 1));
        let opened_at_ms = self.next_time();
        let terminal = Terminal { id: id.clone(), workspace_id: workspace.clone(), opened_at_ms, rev: Rev::default() };
        self.terminals.push((terminal, TerminalShows { size, bytes: shows.to_vec() }));
        id
    }

    #[expect(clippy::unwrap_used, reason = "test builder panics loudly on unknown workspace id")]
    pub fn workspace_mut(&mut self, id: &WorkspaceId) -> &mut Workspace {
        self.workspaces.iter_mut().find(|w| &w.id == id).unwrap()
    }

    pub fn observe(&mut self, observation: Observation) {
        let key = observation.key();
        self.observations.retain(|held| held.key() != key);
        self.observations.push(observation);
    }

    pub fn observed(&self, key: &ObservationKey) -> Option<&Observation> {
        self.observations.iter().rev().find(|observation| observation.key() == *key)
    }

    /// Offers `catalog` for `agent` in every repository currently in the world, on the local provider.
    pub fn offer_models(&mut self, agent: AgentKind, catalog: &ModelCatalog) {
        let repos: Vec<_> = self.repos.iter().map(|repo| repo.id.clone()).collect();
        for repo in repos {
            let key = ModelListKey { agent, repo, provider: "local".into(), account: None, cli_version: None };
            self.observe(observed::catalog(key.clone(), catalog.clone()));
            self.model_lists.push(ModelList { key, lookup: ModelLookup::Answered, rev: Rev::default() });
        }
    }

    pub(super) fn next_time(&mut self) -> i64 {
        self.records += 1;
        START_MS + RECORD_GAP_MS * self.records
    }
}

pub(super) fn default_claude() -> AgentDescription {
    AgentDescription {
        login: Some(LoginDescription {
            made_with: "claude setup-token".into(),
            lasts_ms: Some(365 * 24 * 60 * 60 * 1000),
        }),
        ..protocol::fixtures::claude()
    }
}
