use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use agent::{account_for, control_agent, running_agents, start_agent, stop_agent, title_for};
use agents::AgentProcess;
use connection::Closing;
use moves::Moves;
use outbox::Outbox;
use parking_lot::Mutex;
use protocol::Build;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ByteRange, RunId, SessionId};
use protocol::paths::AGENTS_DIR;
use protocol::prompt::Prompt;
use protocol::worker::{
    AccountFor, AgentStop, AttachmentWrite, AttachmentWritten, FileOpenAt, FilePages, FilePatch, FileRead, FileReadAt,
    FileReadRange, FolderRead, GitDiff, GitStatus, ListChangedFiles, ReadRepoUrl, Received, ServeTools, SetupLog,
    SetupLogReply, SummarizeChanges, TerminalStop, TitleFor, ToolsServing, WorkerFrame, WorkerRequest, WorkerResponse,
};
use scripts::{Setup, prepare_base_image, run_archive_script, run_setup, stop_setup_script};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tracing::info;
use worktrees::Watches;

use super::holding::Holding;
use super::{agent, connection, moves, outbox, scripts, worktrees};
use crate::asks::Asks;
use crate::branch_watch::Whose;
use crate::deleting::Deleter;
use crate::git::{ChangeSummaries, Clones};
use crate::git_environment::{CredentialHelper, GitEnvironment};
use crate::terminals::Terminals;
use crate::tools::{ComputerHelper, Computers, Lease, Tools};
use crate::{git, setup};

/// Enough to see what went wrong, without sending a whole install log across.
const SETUP_LOG_TAIL_BYTES: u64 = 256 * 1024;
/// Enough for every agent to be waiting on an answer at once.
const QUEUED_ASKS: usize = 64;

pub struct Config {
    pub build: Build,
    pub workspaces_root: PathBuf,
    pub state_dir: PathBuf,
    /// Shared by every worker its provider runs on the machine, and outlives any instance.
    pub clones_dir: PathBuf,
    pub home: Option<PathBuf>,
    pub path: Option<OsString>,
    /// An agent CLI to use without searching.
    pub claude_bin: Option<PathBuf>,
    pub codex_bin: Option<PathBuf>,
    pub antigravity_bin: Option<PathBuf>,
    /// Where one-off agent calls run, each in a new empty directory, with no project's instructions above it.
    pub scratch_dir: PathBuf,
    pub deleter: Deleter,
    pub credential_helper: CredentialHelper,
    /// The daemon, which starts a terminal's shell on its PTY on Unix, so the worker doesn't fork, as `process::OnPty`
    /// says. Windows doesn't run it.
    pub pty_starter: PathBuf,
    /// What runs each chat's helper for using apps.
    pub computer_helper: ComputerHelper,
    /// What every process the worker starts is given beyond the worker's own environment, before the hub's git
    /// credential: `Environment::NONE` in the product, and a test's whole environment in a test. The worker takes
    /// git's repository variables out of it, as `git::in_no_repository` says.
    pub machine: process::Environment,
    /// Set when another worker serves the instance already. This one answers every request with it rather than exit,
    /// since the hub ends the instance of a worker that failed to start, which would end the one serving it.
    pub refused: Option<String>,
    pub timers: crate::Timers,
}

pub(super) struct RunningAgent {
    pub(super) process: Arc<dyn AgentProcess>,
    pub(super) run: RunId,
    pub(super) holding: Arc<Holding>,
    /// The hub's tool servers as the agent was last given them, which say which of those it reports are the hub's.
    pub(super) tools: Given,
    /// Ends the chat's helper as the agent's entry goes, which every way an agent ends comes to.
    pub(super) _computer: Lease,
}

pub(super) type Given = Arc<Mutex<Option<agents::ToolServers>>>;

pub(super) struct State {
    pub(super) config: Config,
    pub(super) agents: Mutex<HashMap<SessionId, RunningAgent>>,
    /// Serializes starts, so two requests can't launch two processes for one conversation.
    pub(super) start_lock: tokio::sync::Mutex<()>,
    /// Serializes every patch the worker applies, so two saves of one file can't both read it before either writes.
    /// One for all files, since a patch is quick: finding a hunk takes a step for each place its rarest line is, after
    /// steps linear in the file's length, which is at most a read's 4 MB.
    pub(super) patch_lock: tokio::sync::Mutex<()>,
    /// Set under `start_lock` once the worker is stopping, so a start still in flight can't add an agent after the
    /// worker has decided what to stop.
    pub(super) shutting_down: AtomicBool,
    pub(super) setup: Arc<Mutex<Setup>>,
    /// Set once the worker is stopping, so a one-off call under way gives up rather than keep it running.
    pub(super) stopping: watch::Sender<bool>,
    pub(super) calls: AtomicU64,
    pub(super) moves: Moves,
    pub(super) watches: Mutex<Watches>,
    pub(super) outbox: Arc<Outbox>,
    pub(super) asks: Arc<Asks>,
    pub(super) tools: Arc<Tools>,
    pub(super) git_environment: GitEnvironment,
    pub(super) clones: Clones,
    pub(super) changes: ChangeSummaries,
    pub(super) terminals: Terminals,
}

impl State {
    pub(super) fn holding(&self, session_id: &SessionId) -> Option<Arc<Holding>> {
        self.agents.lock().get(session_id).map(|agent| agent.holding.clone())
    }

    /// The session's agent, unless its process has gone. Its entry can outlast the process while its last output is
    /// on the way to the hub.
    pub(super) fn live_agent(&self, session_id: &SessionId) -> Option<Arc<dyn AgentProcess>> {
        let agents = self.agents.lock();
        agents.get(session_id).filter(|agent| !agent.process.is_gone()).map(|agent| agent.process.clone())
    }
}

fn computers(config: &Config) -> Computers {
    let records = config.state_dir.join(AGENTS_DIR);
    Computers::new(config.computer_helper.clone(), config.machine.clone(), records, computer::Limits::PRODUCT)
}

/// Outlives each hub's connection.
#[derive(Clone)]
pub(super) struct Worker {
    pub(super) state: Arc<State>,
    /// Each agent's forwarder, so stopping can wait for what the agents said as they stopped.
    pub(super) forwarders: Arc<tokio::sync::Mutex<JoinSet<()>>>,
}

impl Worker {
    pub(super) fn new(config: Config) -> Self {
        let outbox = Arc::new(Outbox::default());
        // Asks go through the outbox unkept, since each hub that connects is asked again until they're answered.
        let (asking, asked) = mpsc::channel::<WorkerFrame>(QUEUED_ASKS);
        tokio::spawn(send_asks(asked, outbox.clone()));
        let asks = Arc::new(Asks::new(asking));
        let git_environment = GitEnvironment::new(&config.state_dir, &config.credential_helper, config.machine.clone());
        // What the last worker left, if it was killed. Not a refused worker's, since the state directory is another
        // worker's, which is serving it.
        if config.refused.is_none() {
            git_environment.remove();
            git::start_lookup(git_environment.current());
        }
        let state = Arc::new(State {
            agents: Mutex::new(HashMap::new()),
            start_lock: tokio::sync::Mutex::new(()),
            patch_lock: tokio::sync::Mutex::new(()),
            shutting_down: AtomicBool::new(false),
            setup: Arc::new(Mutex::new(Setup::Idle)),
            stopping: watch::Sender::new(false),
            calls: AtomicU64::new(0),
            moves: Moves::default(),
            watches: Mutex::new(Watches::default()),
            terminals: Terminals::new(
                outbox.clone(),
                config.state_dir.join(AGENTS_DIR),
                config.pty_starter.clone(),
                config.timers,
            ),
            outbox,
            tools: Arc::new(Tools::new(asks.clone(), config.build, config.timers.wait_poll, computers(&config))),
            clones: Clones::new(config.clones_dir.clone()),
            changes: ChangeSummaries::default(),
            config,
            asks,
            git_environment,
        });
        Self { state, forwarders: Arc::new(tokio::sync::Mutex::new(JoinSet::new())) }
    }

    pub(super) async fn stop(&self, last: Option<Closing>) {
        stop_everything(&self.state, &self.forwarders).await;
        self.state.outbox.detach().await;
        if let Some(last) = last {
            last.finish().await;
        }
    }
}

/// Serves the hub on the worker's stdin and stdout until the hub closes them, then stops everything, so the worker
/// can't outlive its hub. `serve_dialing` serves one that can.
pub async fn serve<R, W>(reader: R, writer: W, config: Config)
where
    R: AsyncRead + Send + Unpin + 'static,
    W: AsyncWrite + Send + Unpin + 'static,
{
    let refused = config.refused.clone();
    let worker = Worker::new(config);
    let last = connection::serve(&worker, reader, writer, refused).await;
    info!(name: "hub.stream_closed", "The hub's stream closed, so agents are stopped");
    worker.stop(Some(last)).await;
}

async fn send_asks(mut asked: mpsc::Receiver<WorkerFrame>, outbox: Arc<Outbox>) {
    while let Some(ask) = asked.recv().await {
        outbox.send(ask).await;
    }
}

async fn stop_everything(state: &State, forwarders: &tokio::sync::Mutex<JoinSet<()>>) {
    {
        // Waits out a start in flight, so its agent is on the list below.
        let _no_more_starts = state.start_lock.lock().await;
        state.shutting_down.store(true, Ordering::SeqCst);
    }
    state.stopping.send_replace(true);
    state.asks.close();
    state.watches.lock().stop_all();
    stop_setup_script(state);
    let agents: Vec<_> = state.agents.lock().values().map(|agent| agent.process.clone()).collect();
    let mut stops = JoinSet::new();
    for agent in agents {
        stops.spawn(async move { agent.stop().await });
    }
    tokio::join!(stops.join_all(), state.terminals.stop_all());
    // After the agents, so their connections close first, and the port isn't left waiting out the server's closes for
    // the next worker to listen on.
    state.tools.stop().await;
    let mut forwarders = std::mem::take(&mut *forwarders.lock().await);
    while forwarders.join_next().await.is_some() {}
    // Once nothing it started is left to read them.
    if state.config.refused.is_none() {
        state.git_environment.remove();
    }
}

#[expect(clippy::too_many_lines, reason = "a flat dispatch, with one short arm per request")]
pub(super) async fn handle(
    state: &Arc<State>,
    forwarders: &Arc<tokio::sync::Mutex<JoinSet<()>>>,
    request: Result<WorkerRequest, serde_json::Error>,
) -> Result<WorkerResponse, ApiError> {
    // One this build can't read is a newer hub's, which does without what this worker refuses, where no answer would
    // hold the hub's call until the connection closes.
    let build = state.config.build.version();
    let unsupported =
        |unreadable: Option<&serde_json::Error>| ApiError::unsupported_request("this worker", build, unreadable);
    // What every process this request starts is given, as the hub last set it before sending this.
    let given = state.git_environment.current();
    match request.map_err(|e| unsupported(Some(&e)))? {
        // About the connection they came on, or to happen in the order they came, which it answers itself.
        WorkerRequest::Hello(_)
        | WorkerRequest::Stop
        | WorkerRequest::GitCredentialSet(_)
        | WorkerRequest::ToolServersSet(_)
        | WorkerRequest::TerminalTyped(_)
        | WorkerRequest::TerminalFit(_) => {
            Err(ApiError::new(ErrorCode::Internal, "the connection answers this itself"))
        }
        WorkerRequest::Received(Received { through }) => {
            state.outbox.received(through).await;
            Ok(WorkerResponse::Ok)
        }
        WorkerRequest::RunningAgents => Ok(running_agents(state)),
        WorkerRequest::Unknown => Err(unsupported(None)),
        WorkerRequest::TerminalStart(start) => state.terminals.start(start, given).await.map(|()| WorkerResponse::Ok),
        WorkerRequest::TerminalRows(asked) => Ok(WorkerResponse::TerminalRows(state.terminals.rows(asked).await?)),
        WorkerRequest::TerminalBounds(asked) => {
            Ok(WorkerResponse::TerminalBounds(state.terminals.bounds(asked).await?))
        }
        WorkerRequest::TerminalText(asked) => Ok(WorkerResponse::TerminalText(state.terminals.text(asked).await?)),
        WorkerRequest::TerminalWatch(watch) => {
            state.terminals.watch(watch, state.outbox.connection().await)?;
            Ok(WorkerResponse::Ok)
        }
        WorkerRequest::TerminalStop(TerminalStop { terminal }) => {
            state.terminals.stop(&terminal).await;
            Ok(WorkerResponse::Ok)
        }
        WorkerRequest::RunningTerminals => Ok(WorkerResponse::RunningTerminals(state.terminals.running())),
        WorkerRequest::NamesGitHas(asked) => worktrees::names_git_has(state, asked).await,
        WorkerRequest::PrepareWorkspace(asked) => worktrees::prepare(state, asked).await,
        WorkerRequest::CaptureArchive(asked) => worktrees::capture_archive(state, asked).await,
        WorkerRequest::RestoreWorkspace(asked) => worktrees::restore(state, asked).await,
        WorkerRequest::RemoveWorkspace(asked) => worktrees::remove(state, asked).await,
        WorkerRequest::WorktreeThere(asked) => worktrees::there(state, asked).await,
        WorkerRequest::AddChildWorktree(asked) => worktrees::add_child(state, asked).await,
        WorkerRequest::GitStatus(GitStatus { path }) => {
            Ok(WorkerResponse::GitStatus(git::status(&given, &path).await?))
        }
        WorkerRequest::GitDiff(GitDiff { path, base_ref }) => {
            Ok(WorkerResponse::GitDiff(git::diff(&given, &path, base_ref.as_deref()).await?))
        }
        WorkerRequest::SummarizeChanges(SummarizeChanges { path, base_ref }) => {
            let summary = state.changes.summarize(&given, Path::new(&path), base_ref.as_deref()).await?;
            Ok(WorkerResponse::ChangeSummary(summary))
        }
        WorkerRequest::ListChangedFiles(ListChangedFiles { path, base_ref, after }) => {
            let page = state.changes.page_after(&given, Path::new(&path), base_ref.as_deref(), &after).await?;
            Ok(WorkerResponse::ChangedFilesPage(page))
        }
        WorkerRequest::DiffFile(asked) => Ok(WorkerResponse::FileDiff(git::diff_file(&given, &asked).await?)),
        WorkerRequest::WatchBranches(asked) => worktrees::watch_branches(state, asked.path, Whose::Own).await,
        WorkerRequest::WatchChanges(asked) => worktrees::watch_changes(state, asked).await,
        WorkerRequest::WatchChildBranches(asked) => worktrees::watch_branches(state, asked.path, Whose::Child).await,
        // Under the machine's git config too, since the git credential's rewriting of GitHub's addresses is the
        // worker's, not the checkout's.
        WorkerRequest::ReadRepoUrl(ReadRepoUrl { path }) => Ok(WorkerResponse::RepoUrl(
            git::repo_url(state.git_environment.without_credential(), Path::new(&path)).await?,
        )),
        WorkerRequest::CloneRepository(asked) => {
            let stopping = state.stopping.subscribe();
            let cloned = git::clone_repository(&given, &asked.url, Path::new(&asked.path), stopping).await?;
            Ok(WorkerResponse::RepoUrl(cloned))
        }
        WorkerRequest::SetupWorkspace(asked) => run_setup(state, &asked.source, &asked.path, &asked.env).await,
        WorkerRequest::CancelSetup => {
            stop_setup_script(state);
            Ok(WorkerResponse::Ok)
        }
        WorkerRequest::SetupLog(SetupLog { path: _ }) => {
            let log = setup::setup_log_path(&state.config.state_dir);
            Ok(WorkerResponse::SetupLog(SetupLogReply { text: setup::read_log_tail(&log, SETUP_LOG_TAIL_BYTES) }))
        }
        WorkerRequest::ArchiveScript(asked) => run_archive_script(state, &asked.source, &asked.path, &asked.env).await,
        WorkerRequest::PrepareBaseImage(asked) => prepare_base_image(state, asked).await,
        WorkerRequest::AttachmentWrite(AttachmentWrite { path, name, data }) => {
            let written = tokio::task::spawn_blocking(move || {
                crate::attachments::write(Path::new(&path), &name, data.as_slice())
            })
            .await
            .map_err(|e| ApiError::new(ErrorCode::Internal, format!("writing an attachment stopped: {e}")))??;
            Ok(WorkerResponse::AttachmentWritten(AttachmentWritten { path: written.to_string_lossy().into_owned() }))
        }
        WorkerRequest::ListFiles(asked) => {
            Ok(WorkerResponse::Files(crate::files::list(&given, Path::new(&asked.path)).await?))
        }
        WorkerRequest::FolderRead(FolderRead { path, folder }) => {
            let files = tokio::task::spawn_blocking(move || crate::files::read_folder(Path::new(&path), &folder))
                .await
                .map_err(|e| ApiError::new(ErrorCode::Internal, format!("reading a folder stopped: {e}")))??;
            Ok(WorkerResponse::Files(files))
        }
        WorkerRequest::FileRead(FileRead { path, file }) => {
            Ok(WorkerResponse::FileContents(crate::files::read(Path::new(&path), &file).await?))
        }
        WorkerRequest::FileReadRange(FileReadRange { path, file, start, length }) => {
            let range = ByteRange::new(start, length)?;
            let part = tokio::task::spawn_blocking(move || crate::files::read_range(Path::new(&path), &file, range))
                .await
                .map_err(|e| ApiError::new(ErrorCode::Internal, format!("reading part of a file stopped: {e}")))??;
            Ok(WorkerResponse::FileRange(part))
        }
        WorkerRequest::FileReadAt(FileReadAt { path, commit, file }) => {
            Ok(WorkerResponse::FileContents(crate::files::read_at(&given, Path::new(&path), &commit, &file).await?))
        }
        WorkerRequest::FileOpenAt(FileOpenAt { path, commit, file }) => {
            Ok(WorkerResponse::FileOpened(crate::files::open_at(&given, Path::new(&path), &commit, &file).await?))
        }
        WorkerRequest::FilePages(FilePages { path, commit, file, page_lines, pages }) => {
            let pages = crate::files::pages(&given, Path::new(&path), &commit, &file, page_lines, &pages).await?;
            Ok(WorkerResponse::FilePages(pages))
        }
        WorkerRequest::FilePatch(FilePatch { path, file, patch: hunks, made_from }) => {
            let _alone = state.patch_lock.lock().await;
            Ok(WorkerResponse::FilePatched(crate::files::patch(Path::new(&path), &file, &hunks, &made_from).await?))
        }
        WorkerRequest::AgentControl(request) => control_agent(state, request).await,
        WorkerRequest::AgentStart(spec) => start_agent(state, forwarders, spec).await,
        WorkerRequest::AgentStop(AgentStop { session_id }) => stop_agent(state, &session_id).await,
        WorkerRequest::TitleFor(TitleFor { agent, prompt, images, login }) => {
            title_for(state, agent, &Prompt::carrying(prompt, images), login).await
        }
        WorkerRequest::AccountFor(AccountFor { agent, login }) => account_for(state, agent, login).await,
        WorkerRequest::ServeTools(ServeTools { port }) => {
            Ok(WorkerResponse::ToolsServing(ToolsServing { port: state.tools.serve(port).await? }))
        }
    }
}
