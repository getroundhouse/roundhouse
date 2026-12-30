use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::attachment::NewAttachment;
use protocol::client::ApiError;
use protocol::model::{Branches, ChangeSummary, ChatId, FileContents, GitDiff, LineCounts, TerminalId, WorktreeFiles};
use protocol::terminal::{TerminalExit, TerminalPicture};
use protocol::worker::ArchivedGit;
use protocol::worker::archiving::ArchiveProgress;
use protocol::worker::preparation::ChatPreparation;
use protocol::worker::setup::SetupState;
use tokio::sync::oneshot;
use worker_execution::OpenExecutions;

use crate::agent::ScriptedAgents;
use crate::calls::{Asked, Call, Hooks, WorkerAnswer, waited};
use crate::executions::{ExecutionCommand, ScriptedExecutions};
use crate::feeds::Published;
use crate::files::WorktreeFilesState;
use crate::provider::Dial;
use crate::serve::Links;
use crate::terminals::{TerminalShows, TerminalsState};
use crate::{WorkerReads, WorktreeTexts};

#[derive(Clone)]
pub struct WorkerConfig {
    pub build: Option<String>,
    pub workspace_root: String,
    pub archive_bundle: Option<ArchivedGit>,
    pub files: WorktreeFilesState,
    pub seeded_terminals: Vec<(TerminalId, i64, TerminalShows)>,
    pub branches: Option<Branches>,
    pub watched_changes: Option<ChangeSummary>,
    pub scripted: Option<ScriptedAgents>,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            build: None,
            workspace_root: "/workspaces".into(),
            archive_bundle: None,
            files: WorktreeFilesState::default(),
            seeded_terminals: Vec::new(),
            branches: None,
            watched_changes: None,
            scripted: None,
        }
    }
}

/// Live-mutable handle to an in-memory stand-in worker, usable both before and after the hub connects to it.
#[derive(Clone)]
pub struct WorkerHandle {
    pub(crate) state: Arc<Mutex<WorkerState>>,
    pub(crate) executions: Arc<ScriptedExecutions>,
    /// Those its scripted agents run.
    chats: Arc<Mutex<Arc<OpenExecutions>>>,
    pub(crate) links: Arc<Links>,
    /// Its own requests, then those of every worker of its registry.
    pub(crate) asked: [Asked; 2],
}

pub(crate) struct WorkerState {
    pub(crate) build: Option<String>,
    pub(crate) workspace_root: String,
    pub(crate) archive_bundle: Option<ArchivedGit>,
    pub(crate) files: WorktreeFilesState,
    pub(crate) terminals: TerminalsState,
    pub(crate) listing_terminals: Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>,
    pub(crate) branches: Published<Option<Branches>>,
    pub(crate) changes: Published<Option<ChangeSummary>>,
    pub(crate) setup: Published<SetupState>,
    pub(crate) archiving: Published<Option<ArchiveProgress>>,
    /// Why it can't be drained, until its process goes.
    pub(crate) undrained: Option<String>,
    pub(crate) prepared: HashMap<ChatId, ChatPreparation>,
    /// The text of each patch it was asked to make.
    pub(crate) patches: Vec<String>,
    pub(crate) unpacked: Vec<ArchivedGit>,
    pub(crate) dial: Option<Dial>,
    /// Those of each title it was asked for with any.
    pub(crate) title_images: Vec<Vec<NewAttachment>>,
    /// Every command for a chat, in the order they arrived.
    pub(crate) commanded: Vec<(ChatId, ExecutionCommand)>,
    pub(crate) hooks: Hooks,
    pub(crate) scripted: Option<ScriptedAgents>,
}

impl WorkerState {
    fn from_config(config: WorkerConfig, hooks: Hooks) -> Self {
        let mut terminals = TerminalsState::default();
        for (id, opened_at_ms, shows) in &config.seeded_terminals {
            terminals.seed(id.clone(), *opened_at_ms, shows);
        }
        Self {
            build: config.build,
            workspace_root: config.workspace_root,
            archive_bundle: config.archive_bundle,
            files: config.files,
            terminals,
            listing_terminals: None,
            branches: Published::new(config.branches),
            changes: Published::new(config.watched_changes),
            setup: Published::new(SetupState::Idle),
            archiving: Published::new(None),
            undrained: None,
            prepared: HashMap::new(),
            patches: Vec::new(),
            unpacked: Vec::new(),
            dial: None,
            title_images: Vec::new(),
            commanded: Vec::new(),
            hooks,
            scripted: config.scripted,
        }
    }
}

impl WorkerHandle {
    pub fn from_config(config: WorkerConfig) -> Self {
        Self::with(config, Hooks::default(), Asked::default())
    }

    pub(crate) fn with(config: WorkerConfig, hooks: Hooks, everyones: Asked) -> Self {
        Self {
            state: Arc::new(Mutex::new(WorkerState::from_config(config, hooks))),
            executions: Arc::default(),
            chats: Arc::default(),
            links: Arc::default(),
            asked: [Asked::default(), everyones],
        }
    }

    /// Speaks for the chats a test runs by hand. Publish for one before the hub first connects it, if scripted agents
    /// run the rest.
    pub fn executions(&self) -> &Arc<ScriptedExecutions> {
        &self.executions
    }

    /// Every command the hub has sent a chat, whoever runs it.
    pub fn commanded(&self) -> Vec<(ChatId, ExecutionCommand)> {
        self.state.lock().commanded.clone()
    }

    /// The text of each patch it was asked to make to a file.
    pub fn patches(&self) -> Vec<String> {
        self.state.lock().patches.clone()
    }

    /// The images it read for each title it was asked for, leaving out those that came with none.
    pub fn title_images(&self) -> Vec<Vec<NewAttachment>> {
        self.state.lock().title_images.clone()
    }

    /// What each restore gave it to unpack.
    pub fn unpacked(&self) -> Vec<ArchivedGit> {
        self.state.lock().unpacked.clone()
    }

    /// Once the hub has recorded everything its chats have said so far, whoever runs them.
    ///
    /// # Panics
    ///
    /// If the hub can't be told any more, such as after the worker ended.
    pub async fn recorded(&self) {
        self.agents_recorded().await;
        self.executions.recorded().await;
    }

    /// Once the hub has recorded everything a test's scripted agents have said so far.
    ///
    /// # Panics
    ///
    /// If the hub can't be told any more, such as after the worker ended.
    pub async fn agents_recorded(&self) {
        let scripted = self.state.lock().scripted.clone();
        if let Some(agents) = scripted {
            agents.published().await;
            let flushed = self.chats().flushed().await;
            flushed.unwrap_or_else(|error| panic!("the hub never recorded it all: {error}"));
        }
    }

    pub(crate) fn chats(&self) -> Arc<OpenExecutions> {
        self.chats.lock().clone()
    }

    /// Those of one kind, in the order they arrived.
    pub fn asked<R: Call>(&self) -> Vec<R> {
        self.asked[0].of()
    }

    /// Answers each `R` first. `None` leaves one to the worker's own state.
    pub fn on<R: Call>(&self, hook: impl Fn(&R) -> Option<WorkerAnswer<R::Reply>> + Send + Sync + 'static) {
        self.state.lock().hooks.set(hook);
    }

    pub(crate) async fn answer<R: Call>(
        &self,
        request: R,
        own: impl FnOnce(&mut WorkerState, R) -> Result<R::Reply, ApiError>,
    ) -> Result<R::Reply, ApiError> {
        let shared = Arc::new(request.clone());
        for asked in &self.asked {
            asked.push(shared.clone());
        }
        let hooks = self.state.lock().hooks.clone();
        match waited(hooks.answer(&request)).await {
            Some(answer) => answer,
            None => own(&mut self.state.lock(), request),
        }
    }

    /// The last thing the hub prepared the chat with.
    pub fn prepared(&self, chat: &ChatId) -> Option<ChatPreparation> {
        self.state.lock().prepared.get(chat).cloned()
    }

    pub fn is_connected(&self) -> bool {
        self.links.current().is_some()
    }

    /// A client for the services the hub gives its workers, while it's connected.
    pub fn hub(&self) -> Option<rrpc::Client> {
        self.links.current()
    }

    /// Loses its connection, as a worker whose network goes does.
    pub fn hang_up(&self) {
        self.links.close();
    }

    /// Reaches the hub again after [`hang_up`](Self::hang_up), with everything it ran still there.
    ///
    /// # Panics
    ///
    /// If no provider started it.
    #[expect(clippy::expect_used, reason = "a test calls it on a worker a provider started")]
    pub async fn dial_again(&self) {
        let dial = self.state.lock().dial.clone().expect("a provider started it");
        dial.reach(self).await.expect("the hub takes the connection");
    }

    /// It can't say that all it ran has gone, however often it's asked. The next worker can.
    pub fn cant_be_drained(&self, why: impl Into<String>) {
        self.state.lock().undrained = Some(why.into());
    }

    /// Its process goes, with what its chats ran and its terminals. A test's settings for it stay.
    pub(crate) fn end(&self) {
        self.links.close();
        self.executions.restart();
        std::mem::take(&mut *self.chats.lock()).close();
        let mut state = self.state.lock();
        state.prepared.clear();
        state.setup = Published::new(SetupState::Idle);
        state.archiving = Published::new(None);
        state.undrained = None;
    }

    pub fn set_build(&self, build: Option<String>) {
        self.state.lock().build = build;
    }

    pub fn worktree_texts(&self) -> WorktreeTexts {
        self.state.lock().files.worktree_texts.clone()
    }

    pub fn set_worktree(&self, worktree: WorktreeFiles) {
        self.state.lock().files.worktree = worktree;
    }

    pub fn set_folder(&self, path: impl Into<String>, files: WorktreeFiles) {
        self.state.lock().files.worktree_folders.insert(path.into(), files);
    }

    /// Has the worktree's watch say `lines` changed, no files, and its diff's base commit as it is now.
    pub fn set_watched_lines(&self, lines: LineCounts) {
        let state = self.state.lock();
        let base_commit = state.files.summarize_changes().base_commit;
        state.changes.set(Some(ChangeSummary { base_commit, files: Vec::new(), lines, left_out: 0 }));
    }

    /// Has the worktree's watch say this, whatever its diff is. `None` says the changes couldn't be read.
    pub fn set_changes(&self, summary: impl Into<Option<ChangeSummary>>) {
        self.state.lock().changes.set(summary.into());
    }

    /// Whether the hub is watching what changed, and so hears [`Self::set_changes`] by itself.
    pub fn changes_are_watched(&self) -> bool {
        self.state.lock().changes.is_followed()
    }

    /// Ends every watch of a worktree, as a worker does before it removes one.
    pub fn end_watches(&self) {
        let mut state = self.state.lock();
        state.branches = Published::new(state.branches.get());
        state.changes = Published::new(state.changes.get());
    }

    pub fn set_branches(&self, branches: Branches) {
        self.state.lock().branches.set(Some(branches));
    }

    pub fn set_file(&self, path: impl Into<String>, contents: FileContents) {
        self.state.lock().files.worktree_files.insert(path.into(), contents);
    }

    pub fn set_base_file(&self, path: impl Into<String>, contents: FileContents) {
        self.state.lock().files.base_files.insert(path.into(), contents);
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

    /// Holds the next list until the sender goes, so a test can disconnect the worker before it replies.
    pub fn hold_terminal_list(&self) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (notify, arrived) = oneshot::channel();
        let (release, held) = oneshot::channel();
        self.state.lock().listing_terminals = Some((notify, held));
        (arrived, release)
    }

    pub fn seed_terminal(&self, id: TerminalId, opened_at_ms: i64, shows: &TerminalShows) {
        self.state.lock().terminals.seed(id, opened_at_ms, shows);
    }

    /// Writes output bytes into a Ghostty terminal, which whoever reads its screen sees.
    pub fn write_terminal_output(&self, id: &TerminalId, bytes: &[u8]) -> Result<(), ApiError> {
        self.state.lock().terminals.write_output(id, bytes)
    }

    /// Has whoever reads the terminal's screen get `picture` next, whatever its program wrote.
    pub fn show_terminal_picture(&self, id: &TerminalId, picture: TerminalPicture) -> Result<(), ApiError> {
        self.state.lock().terminals.show(id, picture)
    }

    /// Its shell exits by itself.
    pub fn end_terminal(&self, id: &TerminalId, exit: TerminalExit) {
        self.state.lock().terminals.end(id, exit);
    }
}
