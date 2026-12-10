//! Records get IDs and times in the order they're made, so a test gets the same data on every run.

use std::collections::HashMap;

use protocol::client::ApiError;
use protocol::client::tool_server_saves::ToolServerSaved;
use protocol::client::tool_sign_ins::ToolSignInBegun;
use protocol::event::SessionEvent;
use protocol::model::{
    Account, AttachmentId, DiffComment, FileContents, GitDiff, GithubAccount, GithubApp, GithubSettings, GithubSignIn,
    GithubSignInStatus, InstanceId, Linking, PORTS_PER_WORKSPACE, Proposal, ReplyHeard, Repo, RepoId, RepoOrigin, Rev,
    Session, SessionId, Subagent, Terminal, TerminalId, ToolServer, Workspace, WorkspaceId, WorktreeFiles,
};
use protocol::tail::Tail;
use protocol::terminal::TerminalSize;

/// 1 November 2026, at 2 PM in UTC, which pictures show times in.
const START_MS: i64 = 1_793_541_600_000;
const RECORD_GAP_MS: i64 = 60_000;
pub(super) const EVENT_GAP_MS: i64 = 1_000;
pub(super) const MINUTE_MS: i64 = 60_000;
pub const HOUR_MS: i64 = 60 * MINUTE_MS;
/// Later than any record a world makes, and on the same day, so a turn that ended says only its time.
pub const NOW_MS: i64 = START_MS + 60 * MINUTE_MS;

#[derive(Default)]
pub struct World {
    pub model_lists: Vec<protocol::model::ModelList>,
    pub agents: Option<Vec<protocol::model::AgentDescription>>,
    pub repos: Vec<Repo>,
    pub workspaces: Vec<Workspace>,
    pub sessions: Vec<Session>,
    /// `seq` from 1 with no gaps, as the protocol promises.
    pub(super) logs: HashMap<SessionId, Vec<SessionEvent>>,
    /// Made from its events by [`Subagent::recorded_from`], so they agree with them.
    pub(super) subagents: HashMap<SessionId, Vec<Subagent>>,
    pub proposals: HashMap<SessionId, Vec<Proposal>>,
    pub tails: HashMap<SessionId, Tail>,
    pub replies_heard: HashMap<SessionId, Vec<ReplyHeard>>,
    pub diffs: HashMap<WorkspaceId, GitDiff>,
    pub comments: HashMap<WorkspaceId, Vec<DiffComment>>,
    pub setup_logs: HashMap<WorkspaceId, String>,
    pub github_says: super::github::GithubSays,
    pub following: super::Following,
    pub asked: super::Asked,
    pub held_list: super::HeldList,
    pub held_replies: super::HeldList,
    /// Client submissions (prompts, queued prompts, comments, approval decisions, proposal answers, conversation mode,
    /// and new workspaces) are refused or held unless this is set.
    pub accept_submissions: bool,
    pub new_workspace_draft: Option<protocol::model::NewWorkspaceDraft>,
    pub hangs_up_reading: super::HangsUp,
    pub attachments: HashMap<AttachmentId, Vec<u8>>,
    pub worktree: WorktreeFiles,
    pub worktree_folders: HashMap<String, WorktreeFiles>,
    pub worktree_files: HashMap<String, FileContents>,
    pub worktree_texts: super::WorktreeTexts,
    pub worktree_videos: HashMap<String, Vec<u8>>,
    /// The diff's files as they were in its base commit, by path.
    pub base_files: HashMap<String, FileContents>,
    /// `None` for a hub of the same build as the app.
    pub hub: Option<HubBuild>,
    pub accounts: Vec<Account>,
    pub account_defaults: Vec<protocol::model::AccountDefault>,
    pub github: Option<GithubSettings>,
    pub github_accounts: Vec<GithubAccount>,
    pub github_sign_ins: Vec<GithubSignIn>,
    /// `None` fails, as when the hub can't read `gh`.
    pub hub_gh_login: Option<protocol::model::GhLogin>,
    /// `None` fails, as when the hub can't read them.
    pub machine_logins: Option<protocol::model::MachineLogins>,
    /// `None` refuses it as read-only, as every change is.
    pub gh_connect_refused: Option<ApiError>,
    /// The hub answers with the app's ID, though it keeps no record of it. `None` refuses it as read-only.
    pub sign_in_answer: Option<GithubSignInStatus>,
    pub github_apps: Vec<GithubApp>,
    pub tool_servers: Vec<ToolServer>,
    pub tool_server_save: ToolServerSaveWorld,
    /// `None` refuses it as read-only.
    pub tool_sign_in_answer: Option<Result<ToolSignInBegun, ApiError>>,
    /// `None` takes it, and says nothing of what comes of it.
    pub tool_server_reload_refused: Option<ApiError>,
    /// `None` refuses it as read-only.
    pub app_look_refused: Option<ApiError>,
    /// `None` refuses pairing. With no `paired_device`, `PairingWait` is left waiting.
    pub pairing: Option<PairingWorld>,
    /// The names of the remote hubs the app has paired with by key, saved to `settings.json` before the window opens.
    pub saved_hubs: Vec<&'static str>,
    /// Each open terminal, and what it shows.
    pub terminals: Vec<(Terminal, TerminalShows)>,
    /// `None` as from a hub that doesn't read the update feed.
    pub hub_update: Option<protocol::model::HubUpdate>,
    pub observations: Vec<protocol::model::Observation>,
    pub worker_reads: HashMap<WorkspaceId, super::WorkerReads>,
    /// Sent once a client follows their level, after the list.
    pub feed: Vec<protocol::client::ObservationNotice>,
    /// Set by [`World::rev`] once the world is served.
    pub(super) listed_at: Rev,
    pub(super) submissions: super::submissions::Submissions,
    records: i64,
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
    /// What a save that waits for the tools to be listed comes to. Any other save is refused as read-only.
    Answers(Result<ToolServerSaved, ApiError>),
}

#[derive(Clone, Copy)]
pub struct HubBuild {
    pub version: &'static str,
    pub number: u64,
    /// A client started it, rather than someone running it themselves.
    pub on_demand: bool,
}

/// The bytes that draw it in a fresh terminal of its size.
#[derive(Clone, Debug)]
pub struct TerminalShows {
    pub size: TerminalSize,
    pub bytes: Vec<u8>,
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

    /// Ready, with setup done.
    pub fn workspace(&mut self, repo: &RepoId, name: &str) -> WorkspaceId {
        let id = WorkspaceId::from(format!("ws-{}", self.workspaces.len() + 1));
        let created_at_ms = self.next_time();
        let port_base = 4000 + PORTS_PER_WORKSPACE * u16::try_from(self.workspaces.len()).unwrap();
        self.workspaces.push(Workspace {
            repo_id: repo.clone(),
            name: name.to_string(),
            branch: name.into(),
            base_ref: Some("origin/main".to_string()),
            path: Some(format!("/workspaces/{name}")),
            instance_id: InstanceId::from("local"),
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

    pub fn workspace_mut(&mut self, id: &WorkspaceId) -> &mut Workspace {
        self.workspaces.iter_mut().find(|w| &w.id == id).unwrap()
    }

    /// A folder git ignores whole is read as `worktree_folders` holds it, and any other the worktree's list holds a
    /// file in is read from that list, as a worker reads either.
    pub(super) fn folder_read(&self, path: &str) -> Option<WorktreeFiles> {
        if let Some(read) = self.worktree_folders.get(path) {
            return Some(read.clone());
        }
        let (mut paths, mut folders) = (Vec::new(), Vec::new());
        for listed in self.worktree.paths.iter().chain(&self.worktree.folders) {
            let Some(rest) = listed.strip_prefix(path).and_then(|rest| rest.strip_prefix('/')) else { continue };
            match rest.split_once('/') {
                Some((folder, _)) => folders.push(format!("{path}/{folder}")),
                None if self.worktree.folders.contains(listed) => folders.push(listed.clone()),
                None => paths.push(listed.clone()),
            }
        }
        if paths.is_empty() && folders.is_empty() && !self.worktree.folders.iter().any(|folder| folder == path) {
            return None;
        }
        folders.sort_unstable();
        folders.dedup();
        paths.sort_unstable();
        Some(WorktreeFiles { paths, folders, truncated: false })
    }

    pub(super) fn next_time(&mut self) -> i64 {
        self.records += 1;
        START_MS + RECORD_GAP_MS * self.records
    }
}
