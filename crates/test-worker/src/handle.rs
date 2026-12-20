use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::capability::{Capabilities, Report};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::model::{
    Branches, ChangeSummary, FileContents, GitDiff, LineCounts, RunId, SessionId, TerminalId, WorktreeFiles,
};
use protocol::tail::StreamDelta;
use protocol::worker::{ArchivedGit, AskId, WorkerAsk, WorkerFrame, WorkerRequest, WorkerResponse};
use tokio::sync::oneshot;

use crate::agent::ScriptedAgents;
use crate::files::WorktreeFilesState;
use crate::sender::WorkerSender;
use crate::terminals::{TerminalShows, TerminalsState};
use crate::{WorkerReads, WorktreeTexts};

/// How a [`RequestHook`] answers a [`WorkerRequest`]: immediately, once a oneshot resolves with a custom reply, or
/// by holding the request until a gate resolves and then running built-in dispatch.
pub enum WorkerAnswer {
    Now(Result<WorkerResponse, ApiError>),
    Later(oneshot::Receiver<Result<WorkerResponse, ApiError>>),
    Hold(oneshot::Receiver<()>),
}

/// Optional override hook invoked before default dispatch for a [`WorkerRequest`]. Returning `Some` answers the call
/// directly; returning `None` falls through to the worker's built-in state.
pub type RequestHook = Arc<dyn Fn(&WorkerRequest) -> Option<WorkerAnswer> + Send + Sync>;

#[derive(Clone)]
pub struct WorkerConfig {
    pub build: Option<String>,
    pub workspace_root: String,
    pub default_capabilities: Capabilities,
    pub archive_bundle: Option<ArchivedGit>,
    pub files: WorktreeFilesState,
    pub seeded_terminals: Vec<(TerminalId, i64, TerminalShows)>,
    pub initial_agents: HashMap<SessionId, RunId>,
    pub branches: Option<Branches>,
    pub watched_changes: Option<ChangeSummary>,
    pub on_request: Option<RequestHook>,
    pub shared_asked: Option<Arc<Mutex<Vec<WorkerRequest>>>>,
    pub scripted: Option<ScriptedAgents>,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            build: None,
            workspace_root: "/workspaces".into(),
            default_capabilities: Capabilities::default(),
            archive_bundle: None,
            files: WorktreeFilesState::default(),
            seeded_terminals: Vec::new(),
            initial_agents: HashMap::new(),
            branches: None,
            watched_changes: None,
            on_request: None,
            shared_asked: None,
            scripted: None,
        }
    }
}

/// Live-mutable handle to an in-memory stand-in worker, usable both before and after the hub connects to it.
#[derive(Clone)]
pub struct WorkerHandle {
    pub(crate) state: Arc<Mutex<WorkerState>>,
    pub(crate) sender: Arc<Mutex<Option<WorkerSender>>>,
}

pub struct WorkerState {
    pub(crate) build: Option<String>,
    pub(crate) workspace_root: String,
    pub(crate) default_capabilities: Capabilities,
    pub(crate) archive_bundle: Option<ArchivedGit>,
    pub(crate) files: WorktreeFilesState,
    pub(crate) terminals: TerminalsState,
    pub(crate) agents: HashMap<SessionId, RunId>,
    pub(crate) branches: Option<Branches>,
    pub(crate) watched_changes: Option<ChangeSummary>,
    pub(crate) on_request: Option<RequestHook>,
    pub(crate) asked: Vec<WorkerRequest>,
    pub(crate) shared_asked: Option<Arc<Mutex<Vec<WorkerRequest>>>>,
    pub(crate) scripted: Option<ScriptedAgents>,
}

impl WorkerState {
    pub(crate) fn from_config(config: WorkerConfig) -> Self {
        let mut terminals = TerminalsState::default();
        for (id, opened_at_ms, shows) in &config.seeded_terminals {
            terminals.seed(id.clone(), *opened_at_ms, shows);
        }
        Self {
            build: config.build,
            workspace_root: config.workspace_root,
            default_capabilities: config.default_capabilities,
            archive_bundle: config.archive_bundle,
            files: config.files,
            terminals,
            agents: config.initial_agents,
            branches: config.branches,
            watched_changes: config.watched_changes,
            on_request: config.on_request,
            asked: Vec::new(),
            shared_asked: config.shared_asked,
            scripted: config.scripted,
        }
    }
}

impl WorkerHandle {
    pub fn from_config(config: WorkerConfig) -> Self {
        Self { state: Arc::new(Mutex::new(WorkerState::from_config(config))), sender: Arc::new(Mutex::new(None)) }
    }

    pub fn sender(&self) -> Option<WorkerSender> {
        self.sender.lock().clone()
    }

    pub fn asked(&self) -> Vec<WorkerRequest> {
        self.state.lock().asked.clone()
    }

    pub fn set_build(&self, build: Option<String>) {
        self.state.lock().build = build;
    }

    pub fn on_request(&self, hook: RequestHook) {
        self.state.lock().on_request = Some(hook);
    }

    pub fn worktree_texts(&self) -> WorktreeTexts {
        self.state.lock().files.worktree_texts.clone()
    }

    pub fn set_files(&self, files: WorktreeFilesState) {
        self.state.lock().files = files;
    }

    pub fn set_worktree(&self, worktree: WorktreeFiles) {
        self.state.lock().files.worktree = worktree;
    }

    pub fn set_folder(&self, path: impl Into<String>, files: WorktreeFiles) {
        self.state.lock().files.worktree_folders.insert(path.into(), files);
    }

    /// Sets what the worker reports as the hub watches the worktree: `lines` changed, no files, and its diff's base
    /// commit as it is now.
    pub fn set_watched_lines(&self, lines: LineCounts) {
        let mut state = self.state.lock();
        let base_commit = state.files.summarize_changes().base_commit;
        state.watched_changes = Some(ChangeSummary { base_commit, files: Vec::new(), lines, left_out: 0 });
    }

    pub fn set_branches(&self, branches: Branches) {
        self.state.lock().branches = Some(branches);
    }

    pub fn set_file(&self, path: impl Into<String>, contents: FileContents) {
        self.state.lock().files.worktree_files.insert(path.into(), contents);
    }

    pub fn set_base_file(&self, path: impl Into<String>, contents: FileContents) {
        self.state.lock().files.base_files.insert(path.into(), contents);
    }

    pub fn set_video(&self, path: impl Into<String>, bytes: Vec<u8>) {
        self.state.lock().files.worktree_videos.insert(path.into(), bytes);
    }

    pub fn set_diff(&self, diff: GitDiff) {
        self.state.lock().files.diff = Some(diff);
    }

    pub fn set_setup_log(&self, log: impl Into<String>) {
        self.state.lock().files.setup_log = log.into();
    }

    pub fn set_worker_reads(&self, reads: WorkerReads) {
        self.state.lock().files.worker_reads = Some(reads);
    }

    pub fn seed_terminal(&self, id: TerminalId, opened_at_ms: i64, shows: &TerminalShows) {
        self.state.lock().terminals.seed(id, opened_at_ms, shows);
    }

    pub fn set_agent(&self, session_id: SessionId, run: RunId) {
        self.state.lock().agents.insert(session_id, run);
    }

    /// Writes output bytes into a Ghostty terminal and streams the updated picture if watched and connected.
    pub fn write_terminal_output(&self, id: &TerminalId, bytes: &[u8]) -> Result<(), ApiError> {
        let sender =
            self.sender().ok_or_else(|| ApiError::new(ErrorCode::Unavailable, "stand-in worker is not connected"))?;
        self.state.lock().terminals.write_output(id, bytes, &sender)
    }

    /// Sends an unsolicited [`WorkerFrame::Changes`] frame through the hub's real `read_frames` pipeline.
    pub fn emit_changes(&self, path: impl Into<String>, summary: ChangeSummary) -> bool {
        self.state.lock().watched_changes = Some(summary.clone());
        self.sender().is_some_and(|s| s.send(WorkerFrame::Changes { path: path.into(), summary: Some(summary) }))
    }

    /// Sends an unsolicited [`WorkerFrame::Branches`] frame through the hub's real `read_frames` pipeline.
    pub fn emit_branches(&self, branches: Branches) -> bool {
        self.state.lock().branches = Some(branches.clone());
        self.sender().is_some_and(|s| s.send(WorkerFrame::Branches { branches }))
    }

    /// Emits a live agent event into the hub's real ingest pipeline.
    pub fn emit_agent_event(&self, session_id: SessionId, run: RunId, body: EventBody) -> bool {
        self.sender().is_some_and(|s| {
            s.send(WorkerFrame::AgentEvent {
                session_id,
                run,
                body,
                raw: None,
                attachments: Vec::new(),
                seq: None,
                timing: None,
            })
        })
    }

    /// Emits a live streaming delta into the hub's real ingest pipeline.
    pub fn emit_agent_delta(&self, session_id: SessionId, run: RunId, delta: StreamDelta) -> bool {
        self.sender().is_some_and(|s| s.send(WorkerFrame::AgentDelta { session_id, run, delta }))
    }

    /// Emits a live capability report into the hub's real ingest pipeline.
    pub fn emit_agent_report(&self, session_id: SessionId, run: RunId, report: Report) -> bool {
        self.sender()
            .is_some_and(|s| s.send(WorkerFrame::AgentReport { session_id, run, report, seq: None, timing: None }))
    }

    /// Sends a worker-originated MCP ask into the hub's real ask pipeline.
    pub fn emit_ask(&self, id: AskId, session_id: SessionId, ask: WorkerAsk) -> bool {
        self.sender().is_some_and(|s| s.send(WorkerFrame::Ask { operation_id: None, id, session_id, ask }))
    }
}
