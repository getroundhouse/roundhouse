use std::collections::HashMap;
use std::sync::Arc;

use hub::{WorkerEnd, WorkerSender};
use parking_lot::Mutex;
use protocol::capability::{Capabilities, Report};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::model::{
    AgentAccount, Branches, ChangeSummary, ChangedFilesPage, GitStatus, RunId, SessionId, TerminalId,
};
use protocol::tail::StreamDelta;
use protocol::worker::{
    AgentControl, AgentSpec, AgentStarted, ArchivedGit, AskId, AttachmentWritten, NamesGitHasReply, PrepareWorkspace,
    RepoUrlReply, RunningAgent, RunningAgentsReply, RunningTerminalsReply, SetupDone, SetupLogReply, TitleReply,
    ToolsServing, WorkerAsk, WorkerFrame, WorkerRequest, WorkerResponse, WorkspaceReady, WorktreeThereReply,
};

use super::WorktreeTexts;
use super::files::WorktreeFilesState;
use super::terminals::{TerminalShows, TerminalsState};

#[derive(Clone, Default)]
pub(crate) struct WorkerConfig {
    pub files: WorktreeFilesState,
    pub seeded_terminals: Vec<(TerminalId, i64, TerminalShows)>,
    pub initial_agents: HashMap<SessionId, RunId>,
    pub branches: Option<Branches>,
    pub watched_changes: Option<ChangeSummary>,
}

/// Handle to a running in-memory stand-in worker, allowing tests to mutate files, push terminal output, emit
/// unsolicited worker frames, or drive scripted agent turns.
#[derive(Clone)]
pub struct WorkerHandle {
    sender: WorkerSender,
    state: Arc<Mutex<WorkerState>>,
}

struct WorkerState {
    files: WorktreeFilesState,
    terminals: TerminalsState,
    agents: HashMap<SessionId, RunId>,
    branches: Option<Branches>,
    watched_changes: Option<ChangeSummary>,
}

impl WorkerHandle {
    pub fn sender(&self) -> &WorkerSender {
        &self.sender
    }

    pub fn worktree_texts(&self) -> WorktreeTexts {
        self.state.lock().files.worktree_texts.clone()
    }

    /// Writes output bytes into a Ghostty terminal and streams the updated picture if watched.
    pub fn write_terminal_output(&self, id: &TerminalId, bytes: &[u8]) -> Result<(), ApiError> {
        self.state.lock().terminals.write_output(id, bytes, &self.sender)
    }

    /// Sends an unsolicited [`WorkerFrame::Changes`] frame through the hub's real `read_frames` pipeline.
    pub fn emit_changes(&self, path: impl Into<String>, summary: ChangeSummary) -> bool {
        self.sender.send(WorkerFrame::Changes { path: path.into(), summary })
    }

    /// Sends an unsolicited [`WorkerFrame::Branches`] frame through the hub's real `read_frames` pipeline.
    pub fn emit_branches(&self, branches: Branches) -> bool {
        self.sender.send(WorkerFrame::Branches { branches })
    }

    /// Emits a live agent event into the hub's real ingest pipeline.
    pub fn emit_agent_event(&self, session_id: SessionId, run: RunId, body: EventBody) -> bool {
        self.sender.send(WorkerFrame::AgentEvent {
            session_id,
            run,
            body,
            raw: None,
            attachments: Vec::new(),
            seq: None,
        })
    }

    /// Emits a live streaming delta into the hub's real ingest pipeline.
    pub fn emit_agent_delta(&self, session_id: SessionId, run: RunId, delta: StreamDelta) -> bool {
        self.sender.send(WorkerFrame::AgentDelta { session_id, run, delta })
    }

    /// Emits a live capability report into the hub's real ingest pipeline.
    pub fn emit_agent_report(&self, session_id: SessionId, run: RunId, report: Report) -> bool {
        self.sender.send(WorkerFrame::AgentReport { session_id, run, report, seq: None })
    }

    /// Sends a worker-originated MCP ask into the hub's real ask pipeline.
    pub fn emit_ask(&self, id: AskId, session_id: SessionId, ask: WorkerAsk) -> bool {
        self.sender.send(WorkerFrame::Ask { id, session_id, ask })
    }
}

pub(crate) fn spawn_worker(end: WorkerEnd, config: WorkerConfig) -> WorkerHandle {
    let mut terminals = TerminalsState::default();
    for (id, opened_at_ms, shows) in &config.seeded_terminals {
        terminals.seed(id.clone(), *opened_at_ms, shows);
    }
    let sender = end.sender();
    let state = Arc::new(Mutex::new(WorkerState {
        files: config.files,
        terminals,
        agents: config.initial_agents,
        branches: config.branches,
        watched_changes: config.watched_changes,
    }));
    let handle = WorkerHandle { sender, state: Arc::clone(&state) };
    tokio::spawn(run_worker(end, state));
    handle
}

async fn run_worker(mut end: WorkerEnd, state: Arc<Mutex<WorkerState>>) {
    let sender = end.sender();
    while let Some((id, request)) = end.next_call().await {
        if matches!(request, WorkerRequest::Stop) {
            let _ = sender.reply(id, Ok(WorkerResponse::Ok));
            break;
        }
        let outcome = handle_request(&state, &sender, request);
        let _ = sender.reply(id, outcome);
    }
}

#[expect(clippy::too_many_lines, reason = "flat dispatch with one short arm per WorkerRequest variant")]
fn handle_request(
    state: &Mutex<WorkerState>,
    sender: &WorkerSender,
    request: WorkerRequest,
) -> Result<WorkerResponse, ApiError> {
    use WorkerRequest as R;
    use WorkerResponse as W;

    let mut worker = state.lock();
    match request {
        R::Stop
        | R::Received(_)
        | R::CancelSetup
        | R::ArchiveScript(_)
        | R::RemoveWorkspace(_)
        | R::RestoreWorkspace(_)
        | R::WatchChildBranches(_)
        | R::GitCredentialSet(_)
        | R::ToolServersSet(_)
        | R::TerminalTyped(_) => Ok(W::Ok),
        R::Hello(_) => Err(ApiError::new(ErrorCode::Unsupported, "in-memory worker skips hello")),
        R::RunningAgents => Ok(W::RunningAgents(RunningAgentsReply {
            agents: worker
                .agents
                .iter()
                .map(|(session_id, run)| RunningAgent {
                    session_id: session_id.clone(),
                    run: *run,
                    capabilities: Box::new(Capabilities::default()),
                    unread: None,
                    approvals: None,
                })
                .collect(),
        })),
        R::NamesGitHas(_) => Ok(W::NamesGitHas(NamesGitHasReply { names: Vec::new() })),
        R::PrepareWorkspace(prepare) => Ok(W::WorkspaceReady(prepare_workspace(&prepare))),
        R::CaptureArchive(_) => {
            Ok(W::ArchivedGit(ArchivedGit { branches: Vec::new(), bundle: None, bundle_omitted: false }))
        }
        R::WorktreeThere(_) => Ok(W::WorktreeThere(WorktreeThereReply { there: true })),
        R::AddChildWorktree(_) => Err(ApiError::new(ErrorCode::Unsupported, "child worktree creation not scripted")),
        R::GitStatus(_) => Ok(W::GitStatus(GitStatus::default())),
        R::GitDiff(_) => Ok(W::GitDiff(worker.files.whole_diff())),
        R::SummarizeChanges(_) => Ok(W::ChangeSummary(worker.files.summarize_changes())),
        R::ListChangedFiles(_) => Ok(W::ChangedFilesPage(ChangedFilesPage {
            base_commit: worker.files.summarize_changes().base_commit,
            files: Vec::new(),
            left_out: 0,
        })),
        R::DiffFile(diff) => Ok(W::FileDiff(worker.files.diff_file(diff.file, diff.untracked, diff.first_line)?)),
        R::WatchBranches(_) => {
            if let Some(branches) = worker.branches.clone() {
                let _ = sender.send(WorkerFrame::Branches { branches });
            }
            Ok(W::Ok)
        }
        R::WatchChanges(watch) => {
            if watch.watching
                && let Some(summary) = worker.watched_changes.clone()
            {
                let _ = sender.send(WorkerFrame::Changes { path: watch.path, summary });
            }
            Ok(W::Ok)
        }
        R::SetupWorkspace(_) => Ok(W::SetupDone(SetupDone { code: Some(0) })),
        R::SetupLog(_) => Ok(W::SetupLog(SetupLogReply { text: worker.files.setup_log.clone() })),
        R::AttachmentWrite(write) => Ok(W::AttachmentWritten(AttachmentWritten {
            path: format!("{}/.context/attachments/{}", write.path, write.name),
        })),
        R::ListFiles(_) => Ok(W::Files(worker.files.worktree.clone())),
        R::FolderRead(read) => Ok(W::Files(worker.files.folder_read(&read.folder)?)),
        R::FileRead(read) => Ok(W::FileContents(worker.files.file_read(&read.file)?)),
        R::FileReadRange(read) => {
            Ok(W::FileRange(worker.files.file_read_range(&read.file, read.start, read.length)?))
        }
        R::FileReadAt(read) => Ok(W::FileContents(worker.files.file_read_at(&read.file)?)),
        R::FileOpenAt(open) => Ok(W::FileOpened(worker.files.file_open_at(&open.file)?)),
        R::FilePages(pages) => {
            Ok(W::FilePages(worker.files.file_pages(&pages.file, pages.page_lines, &pages.pages)?))
        }
        R::FilePatch(patch) => {
            Ok(W::FilePatched(worker.files.file_patch(&patch.file, &patch.patch, &patch.made_from)?))
        }
        R::AgentStart(spec) => Ok(W::AgentStarted(start_agent(&mut worker.agents, &spec))),
        R::AgentControl(control) => Ok(control_agent(&worker.agents, &control)),
        R::AgentStop(stop) => {
            let removed = worker.agents.remove(&stop.session_id).is_some();
            Ok(if removed { W::Ok } else { W::AgentNotRunning })
        }
        R::TitleFor(_) => Ok(W::Title(TitleReply { title: String::new() })),
        R::AccountFor(_) => Ok(W::Account(AgentAccount::default())),
        R::ServeTools(_) => Ok(W::ToolsServing(ToolsServing { port: 9 })),
        R::ReadRepoUrl(_) => Ok(W::RepoUrl(RepoUrlReply { url: None })),
        R::TerminalStart(start) => {
            worker.terminals.start(&start);
            Ok(W::Ok)
        }
        R::TerminalFit(fit) => Ok(W::TerminalFit(worker.terminals.fit(&fit, sender)?)),
        R::TerminalRows(rows) => Ok(W::TerminalRows(worker.terminals.rows(&rows)?)),
        R::TerminalBounds(bounds) => Ok(W::TerminalBounds(worker.terminals.bounds(&bounds)?)),
        R::TerminalText(text) => Ok(W::TerminalText(worker.terminals.text(&text)?)),
        R::TerminalWatch(watch) => {
            worker.terminals.watch(&watch, sender)?;
            Ok(W::Ok)
        }
        R::TerminalStop(stop) => {
            worker.terminals.stop(&stop.terminal);
            Ok(W::Ok)
        }
        R::RunningTerminals => Ok(W::RunningTerminals(RunningTerminalsReply { terminals: worker.terminals.running() })),
        R::Unknown => Err(ApiError::new(ErrorCode::Unsupported, "stand-in worker doesn't know that request")),
    }
}

fn prepare_workspace(prepare: &PrepareWorkspace) -> WorkspaceReady {
    WorkspaceReady {
        path: format!("/workspaces/{}", prepare.workspace_name),
        branch: prepare.branch.clone(),
        base_ref: prepare.base_ref.clone().unwrap_or_else(|| "origin/main".into()),
        warnings: Vec::new(),
        branches: None,
    }
}

fn start_agent(agents: &mut HashMap<SessionId, RunId>, spec: &AgentSpec) -> AgentStarted {
    if let Some(&existing) = agents.get(&spec.session_id) {
        return AgentStarted {
            pid: std::process::id(),
            run: existing,
            already_running: true,
            capabilities: Box::new(Capabilities::default()),
        };
    }
    agents.insert(spec.session_id.clone(), spec.run);
    AgentStarted {
        pid: std::process::id(),
        run: spec.run,
        already_running: false,
        capabilities: Box::new(Capabilities::default()),
    }
}

fn control_agent(agents: &HashMap<SessionId, RunId>, control: &AgentControl) -> WorkerResponse {
    if agents.contains_key(&control.session_id) { WorkerResponse::Ok } else { WorkerResponse::AgentNotRunning }
}
