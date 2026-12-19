use agents::{AgentControl, AgentSpec, AgentStarted, AgentStop, Delivery};
use archived::{ArchivedGit, CaptureArchive};
use base_images::{BaseImagePrepared, PrepareBaseImage};
use children::{AddChildWorktree, ChildWorktreeAdded, WatchChildBranches};
use connection::{Hello, HelloReply, Received, RunningAgents, RunningAgentsReply, Stop};
use git_credential::GitCredentialSet;
use one_off::{AccountFor, TitleFor, TitleReply};
use protocol_macros::protocol;
use repo_url::{
    CloneRepository, InitRepository, InspectRepository, LinkRepository, ReadRepoUrl, RemoveProjectClones, RepoUrlReply,
    RepositoryDetails,
};
use serde::{Deserialize, Serialize};
use terminals::{
    RunningTerminals, RunningTerminalsReply, TerminalBounds, TerminalFit, TerminalRows, TerminalStart, TerminalStop,
    TerminalText, TerminalTyped, TerminalWatch,
};
use tool_servers::ToolServersSet;
use tools::{ServeTools, ToolsServing};
use workspaces::{
    ArchiveScript, CancelSetup, NamesGitHas, NamesGitHasReply, PrepareWorkspace, RemoveWorkspace, RestoreWorkspace,
    SetupDone, SetupLog, SetupLogReply, SetupWorkspace, WorkspaceReady, WorktreeThere, WorktreeThereReply,
};
use worktree::{
    AttachmentWrite, AttachmentWritten, DiffFile, FileOpenAt, FilePages, FilePatch, FileRead, FileReadAt,
    FileReadRange, FolderRead, GitDiff, GitStatus, ListChangedFiles, ListFiles, SummarizeChanges, WatchBranches,
    WatchChanges,
};

use super::{
    agents, archived, base_images, children, connection, git_credential, one_off, previous, repo_url, terminals,
    tool_servers, tools, workspaces, worktree,
};
use crate::client::Outcome;
use crate::model;
use crate::model::{AgentAccount, FileContents, FileOpened, FilePatched, WorktreeFile, WorktreeFiles};
use crate::terminal::{TerminalBoundsReply, TerminalFitReply, TerminalRowsReply, TerminalTextReply};
use crate::versions::Versions;

/// Apart from the client protocol's, so a break in one doesn't break the other.
pub const WORKER_PROTOCOL_VERSION: u32 = 6;

/// This build's version, and the one before, for a worker of an older build. The update feed says it of each release,
/// so an app can take one whose hub speaks every worker at work.
pub const HUB_SPEAKS: Versions = Versions { oldest: previous::VERSION, newest: WORKER_PROTOCOL_VERSION };

pub trait Request {
    type Reply: Reply;

    fn into_request(self) -> WorkerRequest;
}

pub trait Reply: Sized + serde::Serialize + serde::de::DeserializeOwned + Send + 'static {
    fn tagged(self) -> WorkerResponse;

    /// Gives the response back when it's of another kind, for whoever asked to say so.
    #[expect(
        clippy::result_large_err,
        reason = "a reply is moved once, as it's read, so boxing one of another kind would only add an allocation"
    )]
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse>;
}

impl Reply for () {
    fn tagged(self) -> WorkerResponse {
        WorkerResponse::Ok
    }

    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::Ok = response else { return Err(response) };
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WorkerCall {
    pub id: u64,
    pub request: WorkerRequest,
}

#[protocol]
pub trait Worker {
    #[call(stream = control, retry = never)]
    fn hello(request: Hello) -> HelloReply;
    #[call(stream = control, retry = never, unit)]
    fn stop(request: Stop) -> ();
    #[call(stream = control, retry = never)]
    fn received(request: Received) -> ();
    // During takeover the hub must learn the connection dropped before either call can fail. Otherwise a
    // worker that is about to dial again could be treated as gone.
    #[call(stream = control, retry = safe, unit)]
    fn running_agents(request: RunningAgents) -> RunningAgentsReply;
    #[call(stream = control, retry = safe, unit)]
    fn running_terminals(request: RunningTerminals) -> RunningTerminalsReply;
    #[call(stream = control, retry = never)]
    fn watch_branches(request: WatchBranches) -> ();
    #[call(stream = control, retry = never)]
    fn watch_changes(request: WatchChanges) -> ();
    #[call(stream = control, retry = never)]
    fn watch_child_branches(request: WatchChildBranches) -> ();
    #[call(stream = control, retry = never)]
    fn setup_workspace(request: SetupWorkspace) -> SetupDone;
    #[call(stream = control, retry = never, unit)]
    fn cancel_setup(request: CancelSetup) -> ();
    #[call(stream = control, retry = never)]
    fn agent_start(request: AgentSpec) -> AgentStarted;
    #[call(stream = control, retry = never)]
    fn agent_control(request: AgentControl) -> Delivery;
    #[call(stream = control, retry = never)]
    fn agent_stop(request: AgentStop) -> Delivery;
    #[call(stream = control, retry = never)]
    fn git_credential_set(request: GitCredentialSet) -> ();
    #[call(stream = control, retry = never)]
    fn tool_servers_set(request: ToolServersSet) -> ();
    #[call(stream = control, retry = never)]
    fn terminal_typed(request: TerminalTyped) -> ();
    #[call(stream = control, retry = never)]
    fn terminal_fit(request: TerminalFit) -> TerminalFitReply;
    #[call(stream = control, retry = never)]
    fn terminal_watch(request: TerminalWatch) -> ();
    #[call(stream = control, retry = safe)]
    fn terminal_stop(request: TerminalStop) -> ();

    #[call(stream = independent, retry = safe)]
    fn names_git_has(request: NamesGitHas) -> NamesGitHasReply;
    #[call(stream = independent, retry = never)]
    fn prepare_workspace(request: PrepareWorkspace) -> WorkspaceReady;
    #[call(stream = independent, retry = never)]
    fn remove_workspace(request: RemoveWorkspace) -> ();
    #[call(stream = independent, retry = safe)]
    fn worktree_there(request: WorktreeThere) -> WorktreeThereReply;
    // The hub reconciles a missing reply only after the link closes. A reset on a separate stream could leave
    // the link open after Git has made the worktree.
    #[call(stream = control, retry = never)]
    fn add_child_worktree(request: AddChildWorktree) -> ChildWorktreeAdded;
    #[call(stream = independent, retry = safe)]
    fn git_status(request: GitStatus) -> model::GitStatus;
    #[call(stream = independent, retry = safe)]
    fn summarize_changes(request: SummarizeChanges) -> model::ChangeSummary;
    #[call(stream = independent, retry = safe)]
    fn list_changed_files(request: ListChangedFiles) -> model::ChangedFilesPage;
    #[call(stream = independent, retry = safe)]
    fn list_changed_files_at(request: super::ListChangedFilesAt) -> model::ChangedFilesPage;
    #[call(stream = independent, retry = safe)]
    fn setup_log(request: SetupLog) -> SetupLogReply;
    #[call(stream = independent, retry = never)]
    fn archive_script(request: ArchiveScript) -> ();
    #[call(stream = independent, retry = never)]
    fn prepare_base_image(request: PrepareBaseImage) -> BaseImagePrepared;
    #[call(stream = independent, retry = never)]
    fn run_image_script(request: super::RunImageScript) -> SetupDone;
    #[call(stream = independent, retry = safe)]
    fn list_files(request: ListFiles) -> WorktreeFiles;
    #[call(stream = independent, retry = safe)]
    fn folder_read(request: FolderRead) -> WorktreeFiles;
    #[call(stream = independent, retry = safe)]
    fn file_open_at(request: FileOpenAt) -> FileOpened;
    #[call(stream = transfer, retry = never)]
    fn title_for(request: TitleFor) -> TitleReply;
    #[call(stream = independent, retry = never)]
    fn account_for(request: AccountFor) -> AgentAccount;
    #[call(stream = independent, retry = never)]
    fn serve_tools(request: ServeTools) -> ToolsServing;
    #[call(stream = independent, retry = safe)]
    fn inspect_repository(request: InspectRepository) -> RepositoryDetails;
    #[call(stream = independent, retry = never)]
    fn init_repository(request: InitRepository) -> ();
    #[call(stream = independent, retry = safe)]
    fn remove_project_clones(request: RemoveProjectClones) -> ();
    #[call(stream = independent, retry = never)]
    fn link_repository(request: LinkRepository) -> ();
    #[call(stream = independent, retry = safe)]
    fn read_repo_url(request: ReadRepoUrl) -> RepoUrlReply;
    #[call(stream = independent, retry = never)]
    fn clone_repository(request: CloneRepository) -> RepoUrlReply;
    #[call(stream = independent, retry = safe)]
    fn terminal_start(request: TerminalStart) -> ();
    #[call(stream = independent, retry = safe)]
    fn terminal_rows(request: TerminalRows) -> TerminalRowsReply;
    #[call(stream = independent, retry = safe)]
    fn terminal_bounds(request: TerminalBounds) -> TerminalBoundsReply;
    #[call(stream = independent, retry = safe)]
    fn terminal_text(request: TerminalText) -> TerminalTextReply;

    #[call(stream = transfer, retry = safe)]
    fn read_tool_files(request: tools::ReadToolFiles) -> tools::ToolFiles;
    #[call(stream = transfer, retry = never)]
    fn capture_archive(request: CaptureArchive) -> ArchivedGit;
    #[call(stream = transfer, retry = never)]
    fn restore_workspace(request: RestoreWorkspace) -> ();
    #[call(stream = transfer, retry = safe)]
    fn git_diff(request: GitDiff) -> model::GitDiff;
    #[call(stream = transfer, retry = safe)]
    fn diff_file(request: DiffFile) -> model::FileDiff;
    #[call(stream = transfer, retry = never)]
    fn attachment_write(request: AttachmentWrite) -> AttachmentWritten;
    #[call(stream = transfer, retry = safe)]
    fn file_read(request: FileRead) -> WorktreeFile;
    #[call(stream = transfer, retry = safe)]
    fn file_read_range(request: FileReadRange) -> model::FileRange;
    #[call(stream = transfer, retry = safe)]
    fn file_read_at(request: FileReadAt) -> FileContents;
    #[call(stream = transfer, retry = safe)]
    fn file_pages(request: FilePages) -> model::FilePages;
    #[call(stream = transfer, retry = never)]
    fn file_patch(request: FilePatch) -> FilePatched;
}

crate::rpc::shared_responses! {
    WorkerResponse, Reply;
    Hello(HelloReply),
    RunningAgents(RunningAgentsReply),
    Ok,
    NamesGitHas(NamesGitHasReply),
    WorkspaceReady(WorkspaceReady),
    ArchivedGit(ArchivedGit),
    WorktreeThere(WorktreeThereReply),
    ChildWorktreeAdded(ChildWorktreeAdded),
    GitStatus(model::GitStatus),
    GitDiff(model::GitDiff),
    ChangeSummary(model::ChangeSummary),
    ChangedFilesPage(model::ChangedFilesPage),
    FileDiff(model::FileDiff),
    SetupDone(SetupDone),
    SetupLog(SetupLogReply),
    BaseImagePrepared(BaseImagePrepared),
    AttachmentWritten(AttachmentWritten),
    Files(WorktreeFiles),
    FileContents(WorktreeFile),
    FileOpened(FileOpened),
    FilePages(model::FilePages),
    FileRange(model::FileRange),
    FilePatched(FilePatched),
    AgentStarted(AgentStarted),
    AgentNotRunning,
    AfterTheTurn,
    Title(TitleReply),
    Account(AgentAccount),
    ToolsServing(ToolsServing),
    ToolFiles(tools::ToolFiles),
    RepoUrl(RepoUrlReply),
    RepositoryDetails(RepositoryDetails),
    TerminalRows(TerminalRowsReply),
    TerminalBounds(TerminalBoundsReply),
    TerminalText(TerminalTextReply),
    TerminalFit(TerminalFitReply),
    RunningTerminals(RunningTerminalsReply),
}

pub type WorkerOutcome = Outcome<WorkerResponse>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_with_no_fields_is_sent_as_its_own_method() {
        let sent = |request: WorkerRequest| serde_json::to_string(&request).unwrap();

        assert_eq!(sent(Stop.into_request()), r#"{"method":"stop"}"#);
        assert_eq!(sent(RunningAgents.into_request()), r#"{"method":"running_agents"}"#);
        assert_eq!(sent(CancelSetup.into_request()), r#"{"method":"cancel_setup"}"#);
        assert_eq!(sent(RunningTerminals.into_request()), r#"{"method":"running_terminals"}"#);
    }

    #[test]
    fn a_reply_with_no_fields_reads_as_what_it_says_and_any_other_is_given_back() {
        let title = WorkerResponse::Title(TitleReply { title: "Fix the login bug".into() });

        assert_eq!(<()>::read(WorkerResponse::Ok), Ok(()));
        assert_eq!(<()>::read(WorkerResponse::AgentNotRunning), Err(WorkerResponse::AgentNotRunning));
        assert_eq!(Delivery::read(WorkerResponse::Ok), Ok(Delivery::Delivered));
        assert_eq!(Delivery::read(WorkerResponse::AgentNotRunning), Ok(Delivery::AgentNotRunning));
        assert_eq!(Delivery::read(WorkerResponse::AfterTheTurn), Ok(Delivery::AfterTheTurn));
        assert_eq!(Delivery::read(title.clone()), Err(title.clone()));
        assert_eq!(model::GitStatus::read(title.clone()), Err(title));
    }
}
