use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::capability::Capabilities;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentAccount, ChangedFilesPage, GitStatus, RunId, SessionId};
use protocol::worker::{
    AgentControl, AgentSpec, AgentStarted, ArchivedGit, AttachmentWritten, BaseImagePrepared, HelloReply,
    NamesGitHasReply, PrepareWorkspace, RepoUrlReply, RunningAgent, RunningAgentsReply, RunningTerminalsReply,
    SetupDone, SetupLogReply, TitleReply, ToolsServing, WORKER_PROTOCOL_VERSION, WorkerFrame, WorkerRequest,
    WorkerResponse, WorkspaceReady, WorktreeThereReply,
};

use crate::handle::{WorkerAnswer, WorkerState};
use crate::sender::WorkerSender;

pub(crate) fn handle_request(state: &Mutex<WorkerState>, request: &WorkerRequest) -> Option<WorkerAnswer> {
    let (hook, shared_asked) = {
        let mut worker = state.lock();
        worker.asked.push(request.clone());
        (worker.on_request.clone(), worker.shared_asked.clone())
    };
    if let Some(shared) = shared_asked {
        shared.lock().push(request.clone());
    }
    if let Some(hook) = hook
        && let Some(answer) = hook(request)
    {
        return Some(answer);
    }
    None
}

pub(crate) fn default_dispatch(
    state: &Arc<Mutex<WorkerState>>,
    sender: &WorkerSender,
    request: WorkerRequest,
) -> WorkerAnswer {
    let scripted = state.lock().scripted.clone();
    if let Some(scripted) = scripted {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "all remaining WorkerRequest variants fall through to exhaustive sync_dispatch"
        )]
        match request {
            WorkerRequest::AttachmentWrite(write) => {
                let path = format!("{}/.context/attachments/{}", write.path, write.name);
                scripted.record_attachment(path.clone(), write.data.as_slice().to_vec());
                return WorkerAnswer::Now(Ok(WorkerResponse::AttachmentWritten(AttachmentWritten { path })));
            }
            WorkerRequest::AgentStart(spec) => {
                state.lock().agents.insert(spec.session_id.clone(), spec.run);
                let started = scripted.start(spec, sender.clone(), Arc::clone(state));
                return WorkerAnswer::Now(Ok(WorkerResponse::AgentStarted(started)));
            }
            WorkerRequest::AgentControl(control) => {
                let outcome = scripted
                    .control(control)
                    .map(|ok| if ok { WorkerResponse::Ok } else { WorkerResponse::AgentNotRunning });
                return WorkerAnswer::Now(outcome);
            }
            WorkerRequest::AgentStop(stop) => {
                state.lock().agents.remove(&stop.session_id);
                if let Some(done) = scripted.stop(&stop.session_id) {
                    let (tx, rx) = tokio::sync::oneshot::channel();
                    tokio::spawn(async move {
                        let _ = done.await;
                        let _ = tx.send(Ok(WorkerResponse::Ok));
                    });
                    return WorkerAnswer::Later(rx);
                }
                return WorkerAnswer::Now(Ok(WorkerResponse::AgentNotRunning));
            }
            WorkerRequest::TitleFor(asked) => {
                if let Some(outcome) = scripted.title_for(&asked) {
                    return WorkerAnswer::Now(outcome.map(WorkerResponse::Title));
                }
                return WorkerAnswer::Now(Ok(WorkerResponse::Title(TitleReply { title: String::new() })));
            }
            other => return WorkerAnswer::Now(sync_dispatch(state, sender, other)),
        }
    }
    WorkerAnswer::Now(sync_dispatch(state, sender, request))
}

#[expect(clippy::too_many_lines, reason = "flat dispatch with one short arm per WorkerRequest variant")]
fn sync_dispatch(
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
        | R::RemoveProjectClones(_)
        | R::InitRepository(_)
        | R::LinkRepository(_)
        | R::RemoveWorkspace(_)
        | R::RestoreWorkspace(_)
        | R::WatchChildBranches(_)
        | R::GitCredentialSet(_)
        | R::ToolServersSet(_)
        | R::TerminalTyped(_) => Ok(W::Ok),
        R::Hello(hello) => {
            let version = hello.protocol_version.min(WORKER_PROTOCOL_VERSION);
            Ok(W::Hello(HelloReply {
                durable_retries_v1: false,
                streams: false,
                protocol_version: version,
                build: worker.build.clone(),
                reports_what_it_holds: true,
                takes_history: protocol::model::AgentKind::ALL.to_vec(),
            }))
        }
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
        R::PrepareWorkspace(prepare) => Ok(W::WorkspaceReady(prepare_workspace(&worker.workspace_root, &prepare))),
        R::CaptureArchive(_) => Ok(W::ArchivedGit(worker.archive_bundle.clone().unwrap_or(ArchivedGit {
            branches: Vec::new(),
            bundle: None,
            bundle_omitted: false,
        }))),
        R::WorktreeThere(_) => Ok(W::WorktreeThere(WorktreeThereReply { there: true })),
        R::AddChildWorktree(_) => Err(ApiError::new(ErrorCode::Unsupported, "child worktree creation not scripted")),
        R::PrepareBaseImage(_) => Ok(W::BaseImagePrepared(BaseImagePrepared {
            warnings: vec![],
            code: Some(0),
            base_ref: "origin/main".into(),
            commit: "0000000".into(),
        })),
        R::GitStatus(_) => Ok(W::GitStatus(GitStatus::default())),
        R::GitDiff(_) => Ok(W::GitDiff(worker.files.whole_diff())),
        R::SummarizeChanges(_) => Ok(W::ChangeSummary(worker.files.summarize_changes())),
        R::ListChangedFiles(_) | R::ListChangedFilesAt(_) => Ok(W::ChangedFilesPage(ChangedFilesPage {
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
                let _ = sender.send(WorkerFrame::Changes { path: watch.path, summary: Some(summary) });
            }
            Ok(W::Ok)
        }
        R::RunImageScript(_) | R::SetupWorkspace(_) => Ok(W::SetupDone(SetupDone { code: Some(0) })),
        R::SetupLog(_) => Ok(W::SetupLog(SetupLogReply { text: worker.files.setup_log.clone() })),
        R::AttachmentWrite(write) => Ok(W::AttachmentWritten(AttachmentWritten {
            path: format!("{}/.context/attachments/{}", write.path, write.name),
        })),
        R::ListFiles(_) => Ok(W::Files(worker.files.worktree.clone())),
        R::FolderRead(read) => Ok(W::Files(worker.files.folder_read(&read.folder)?)),
        R::FileRead(read) => Ok(W::FileContents(worker.files.file_read(read.file.as_str())?)),
        R::FileReadRange(read) => {
            Ok(W::FileRange(worker.files.file_read_range(&read.file, read.start, read.length)?))
        }
        R::FileReadAt(read) => Ok(W::FileContents(worker.files.file_read_at(&read.file)?.into())),
        R::FileOpenAt(open) => Ok(W::FileOpened(worker.files.file_open_at(&open.file)?)),
        R::FilePages(pages) => {
            Ok(W::FilePages(worker.files.file_pages(&pages.file, pages.page_lines, &pages.pages)?))
        }
        R::FilePatch(patch) => {
            Ok(W::FilePatched(worker.files.file_patch(patch.file.as_str(), &patch.patch, &patch.made_from)?))
        }
        R::AgentStart(spec) => {
            let caps = worker.default_capabilities.clone();
            Ok(W::AgentStarted(start_agent(&mut worker.agents, &spec, caps)))
        }
        R::AgentControl(control) => Ok(control_agent(&worker.agents, &control)),
        R::AgentStop(stop) => {
            let removed = worker.agents.remove(&stop.session_id).is_some();
            Ok(if removed { W::Ok } else { W::AgentNotRunning })
        }
        R::TitleFor(_) => Ok(W::Title(TitleReply { title: String::new() })),
        R::AccountFor(_) => Ok(W::Account(AgentAccount::default())),
        R::ReadToolFiles(_) => Err(ApiError::new(ErrorCode::Unsupported, "tool files not scripted")),
        R::ServeTools(serve) => Ok(W::ToolsServing(ToolsServing { port: serve.port.unwrap_or(4100) })),
        R::CloneRepository(asked) => Ok(W::RepoUrl(RepoUrlReply { url: Some(asked.url) })),
        R::InspectRepository(_) => {
            Ok(W::RepositoryDetails(protocol::worker::RepositoryDetails { url: None, empty: false }))
        }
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

fn prepare_workspace(root: &str, prepare: &PrepareWorkspace) -> WorkspaceReady {
    WorkspaceReady {
        path: format!("{root}/{}", prepare.workspace_name),
        branch: prepare.branch.clone(),
        base_ref: prepare.base_ref.clone().unwrap_or_else(|| "origin/main".into()),
        warnings: Vec::new(),
        branches: None,
    }
}

fn start_agent(agents: &mut HashMap<SessionId, RunId>, spec: &AgentSpec, capabilities: Capabilities) -> AgentStarted {
    if agents.get(&spec.session_id) == Some(&spec.run) {
        return AgentStarted {
            pid: std::process::id(),
            run: spec.run,
            already_running: true,
            capabilities: Box::new(capabilities),
        };
    }
    agents.insert(spec.session_id.clone(), spec.run);
    AgentStarted {
        pid: std::process::id(),
        run: spec.run,
        already_running: false,
        capabilities: Box::new(capabilities),
    }
}

fn control_agent(agents: &HashMap<SessionId, RunId>, control: &AgentControl) -> WorkerResponse {
    if agents.contains_key(&control.session_id) { WorkerResponse::Ok } else { WorkerResponse::AgentNotRunning }
}
