//! A retry policy says what can be sent again after losing an answer. A call that targets whatever is current,
//! such as cancelling a turn or running setup again, could reach a different turn or run. Terminal input would
//! be typed twice. None of these is replayed automatically.

use protocol_macros::protocol;

use super::messages::{ClientResponse, HubStatus, Reply, Request};
use super::{
    Hello, HelloReply, account_sign_ins, accounts, admin, agent, attachments, comments, conversation, devices, drafts,
    files, github_accounts, github_apps, github_repositories, log, new_workspace, proposals, queue, records,
    references, sessions, subscriptions, terminals, tool_server_checks, tool_server_saves, tool_servers, tool_sign_ins,
    waits, workspaces,
};
use crate::attachment::Attachment;
use crate::find::Found;
use crate::model::{
    Account, DiffComment, FileContents, FileDiff, FileOpened, FilePages, FilePatched, FileRange, GhLogin, GitDiff,
    GitStatus, GithubAccount, GithubApp, GithubSignIn, HubSettings, MachineLogins, NewWorkspaceDraft, OpenQuestion,
    Project, Proposal, Session, Terminal, Workspace, WorktreeFiles,
};
use crate::terminal::{TerminalBoundsReply, TerminalFitReply, TerminalRowsReply, TerminalTextReply};

// Goes at client protocol 8 for JSON application calls. Keep Hello, refusals, Unsupported and pre-Hello recovery.
#[protocol]
pub trait Client {
    #[call(stream = control, retry = never)]
    fn hello(request: Hello) -> HelloReply;

    #[call(stream = control, retry = safe, unit)]
    fn hub_status(request: admin::HubStatus) -> HubStatus;
    #[call(stream = control, retry = never, unit)]
    fn hub_shutdown(request: admin::HubShutdown) -> ();
    #[call(stream = control, retry = never, unit)]
    fn hub_shutdown_if_idle(request: admin::HubShutdownIfIdle) -> ();
    #[call(stream = control, retry = never, unit)]
    fn hub_restart(request: admin::HubRestart) -> ();
    #[call(stream = control, retry = never)]
    fn hub_update_to(request: admin::HubUpdateTo) -> ();
    #[call(stream = control, retry = safe)]
    fn client_in_use(request: admin::ClientInUse) -> ();

    #[subscription(stream = control, retry = never, ack = subscriptions::Subscribed)]
    fn subscribe(request: subscriptions::Subscribe) -> super::HubFrame;

    #[call(stream = control, retry = never)]
    fn tool_server_save(request: tool_server_saves::ToolServerSave) -> tool_server_saves::ToolServerSaved;
    #[call(stream = control, retry = never)]
    fn tool_server_save_cancel(request: tool_server_saves::ToolServerSaveCancel) -> ();

    #[call(stream = control, retry = never)]
    fn terminal_typed(request: terminals::TerminalTyped) -> ();
    #[call(stream = control, retry = never)]
    fn terminal_fit(request: terminals::TerminalFit) -> TerminalFitReply;
    #[call(stream = control, retry = safe)]
    fn terminal_close(request: terminals::TerminalClose) -> Terminal;

    #[call(stream = independent, retry = never, unit)]
    fn pairing_start(request: devices::PairingStart) -> crate::pairing::Pairing;
    #[call(stream = independent, retry = never)]
    fn pairing_wait(request: devices::PairingWait) -> crate::pairing::Device;
    #[call(stream = independent, retry = safe, unit)]
    fn device_list(request: devices::DeviceList) -> devices::Devices;
    #[call(stream = independent, retry = safe)]
    fn device_revoke(request: devices::DeviceRevoke) -> ();

    #[call(stream = independent, retry = never)]
    fn hub_configure(request: admin::HubConfigure) -> HubSettings;

    #[call(stream = independent, retry = durable(client_request_id))]
    fn project_add(request: records::ProjectAdd) -> records::ProjectAddition;
    #[call(stream = independent, retry = never)]
    fn change_project(request: records::ChangeProject) -> Project;
    #[call(stream = independent, retry = never)]
    fn change_archive(request: records::ChangeArchive) -> Workspace;
    #[call(stream = independent, retry = safe)]
    fn check_project_folder(request: records::CheckProjectFolder) -> records::ProjectFolder;
    #[call(stream = independent, retry = safe)]
    fn project_progress(request: records::ProjectProgress) -> records::ProjectAddition;
    #[call(stream = independent, retry = durable)]
    fn project_rename(request: records::ProjectRename) -> Project;
    #[call(stream = independent, retry = keyed(client_request_id))]
    fn start_image_setup(request: super::machines::StartImageSetup) -> new_workspace::NewWorkspaceMade;
    #[call(stream = independent, retry = never)]
    fn change_provider(request: super::machines::ChangeProvider) -> ();
    #[call(stream = independent, retry = never)]
    fn save_workspace_scripts(request: super::machines::SaveWorkspaceScripts) -> Project;
    #[call(stream = independent, retry = safe)]
    fn machine_info(request: super::machines::ReadMachineInfo) -> super::machines::MachineInfo;
    #[call(stream = independent, retry = never)]
    fn choose_local_cli(request: super::machines::ChooseLocalCli) -> super::machines::MachineInfo;
    #[call(stream = independent, retry = never)]
    fn change_machine(request: super::machines::ChangeMachine) -> Project;
    #[call(stream = independent, retry = safe)]
    fn read_build_log(request: super::machines::ReadBuildLog) -> super::machines::BuildLog;
    #[call(stream = independent, retry = never)]
    fn repo_add(request: records::RepoAdd) -> Project;
    #[call(stream = independent, retry = never)]
    fn repo_add_linked(request: records::RepoAddLinked) -> Project;

    #[call(stream = independent, retry = safe)]
    fn github_repository_list(
        request: github_repositories::GithubRepositoryList,
    ) -> github_repositories::GithubRepositories;

    #[call(stream = independent, retry = safe)]
    fn list_repository_owners(
        request: github_repositories::ListRepositoryOwners,
    ) -> github_repositories::RepositoryOwners;
    #[call(stream = independent, retry = safe, unit)]
    fn repo_list(request: records::ProjectList) -> records::Projects;

    #[call(stream = independent, retry = safe, unit)]
    fn agent_list(request: admin::AgentList) -> admin::Agents;
    #[call(stream = independent, retry = never)]
    fn models_for(request: admin::ModelsFor) -> crate::model::ModelList;

    #[call(stream = independent, retry = durable(client_request_id))]
    fn workspace_create(request: workspaces::WorkspaceCreate) -> Workspace;
    #[call(stream = independent, retry = safe)]
    fn workspace_list(request: workspaces::WorkspaceList) -> workspaces::Workspaces;
    #[call(stream = independent, retry = never)]
    fn workspace_archive(request: workspaces::WorkspaceArchive) -> Workspace;
    #[call(stream = independent, retry = never)]
    fn workspace_restore(request: workspaces::WorkspaceRestore) -> Workspace;
    #[call(stream = independent, retry = durable)]
    fn workspace_rename(request: workspaces::WorkspaceRename) -> Workspace;
    #[call(stream = independent, retry = never)]
    fn workspace_regenerate_title(request: workspaces::WorkspaceRegenerateTitle) -> Workspace;
    #[call(stream = independent, retry = safe)]
    fn workspace_status(request: workspaces::WorkspaceStatus) -> GitStatus;
    #[call(stream = independent, retry = safe)]
    fn workspace_setup_log(request: workspaces::WorkspaceSetupLog) -> workspaces::SetupLog;
    #[call(stream = independent, retry = never)]
    fn workspace_rerun_setup(request: workspaces::WorkspaceRerunSetup) -> Workspace;
    #[call(stream = independent, retry = safe)]
    fn workspace_pull_request(request: workspaces::WorkspacePullRequest) -> workspaces::PullRequestReply;

    #[call(stream = independent, retry = safe)]
    fn references_read(request: references::ReferencesRead) -> references::References;

    #[call(stream = independent, retry = durable(client_request_id))]
    fn comment_add(request: comments::CommentAdd) -> DiffComment;
    #[call(stream = independent, retry = safe)]
    fn comment_list(request: comments::CommentList) -> comments::Comments;
    #[call(stream = independent, retry = durable)]
    fn comment_edit(request: comments::CommentEdit) -> DiffComment;
    #[call(stream = independent, retry = durable)]
    fn comment_delete(request: comments::CommentDelete) -> ();

    #[call(stream = independent, retry = durable(client_request_id))]
    fn session_create(request: sessions::SessionCreate) -> Session;
    #[call(stream = independent, retry = never)]
    fn session_ensure(request: sessions::SessionEnsure) -> Session;
    #[call(stream = independent, retry = safe)]
    fn session_list(request: sessions::SessionList) -> sessions::Sessions;
    #[call(stream = independent, retry = safe)]
    fn session_get(request: sessions::SessionGet) -> Session;

    #[call(stream = independent, retry = safe)]
    fn session_prompt_list(request: log::SessionPromptList) -> log::Prompts;
    #[call(stream = independent, retry = safe)]
    fn session_compaction_list(request: log::SessionCompactionList) -> log::Compactions;
    #[call(stream = independent, retry = safe)]
    fn session_find(request: log::SessionFind) -> Found;
    #[call(stream = independent, retry = safe)]
    fn transcript_search(request: log::TranscriptSearch) -> log::TranscriptGroups;
    #[call(stream = independent, retry = safe)]
    fn transcript_preview(request: log::TranscriptPreview) -> log::Preview;

    #[call(stream = independent, retry = durable(client_request_id))]
    fn proposal_answer(request: proposals::ProposalAnswer) -> Proposal;
    #[call(stream = independent, retry = durable(client_request_id))]
    fn proposal_reply(request: proposals::ProposalReply) -> Proposal;
    #[call(stream = independent, retry = durable(client_request_id))]
    fn proposal_another_round(request: proposals::ProposalAnotherRound) -> Proposal;
    #[call(stream = independent, retry = safe)]
    fn proposal_revisions_read(request: proposals::ProposalRevisionsRead) -> proposals::ProposalRevisions;

    #[call(stream = independent, retry = durable(client_msg_id, id))]
    fn session_prompt(request: agent::SessionPrompt) -> agent::PromptRecorded;
    #[call(stream = independent, retry = durable(client_msg_id, id))]
    fn session_send(request: agent::SessionSend) -> agent::PromptSent;

    #[call(stream = independent, retry = safe)]
    fn attachment_locate(request: attachments::AttachmentLocate) -> attachments::AttachmentLocation;
    #[call(stream = independent, retry = safe)]
    fn attachment_remove(request: attachments::AttachmentRemove) -> ();

    #[call(stream = independent, retry = never)]
    fn session_assign_account(request: sessions::SessionAssignAccount) -> Session;
    #[call(stream = independent, retry = never)]
    fn session_restart_agent(request: sessions::SessionRestartAgent) -> Session;

    #[call(stream = independent, retry = never)]
    fn account_sign_in_start(request: account_sign_ins::AccountSignInStart) -> account_sign_ins::AccountSignInBegun;
    #[call(stream = independent, retry = safe)]
    fn account_sign_in_finish(request: account_sign_ins::AccountSignInFinish) -> account_sign_ins::AccountSignInEnded;
    #[call(stream = independent, retry = safe)]
    fn account_sign_in_cancel(request: account_sign_ins::AccountSignInCancel) -> ();
    #[call(stream = independent, retry = never)]
    fn account_connect(request: accounts::AccountConnect) -> Account;
    #[call(stream = independent, retry = never)]
    fn account_set_default(request: accounts::AccountSetDefault) -> HubSettings;
    #[call(stream = independent, retry = never)]
    fn account_set_automatic(request: accounts::AccountSetAutomatic) -> HubSettings;
    #[call(stream = independent, retry = never)]
    fn account_disconnect(request: accounts::AccountDisconnect) -> Account;
    #[call(stream = independent, retry = never)]
    fn account_set_reserve(request: accounts::AccountSetReserve) -> Account;

    #[call(stream = independent, retry = never)]
    fn github_account_connect(request: github_accounts::GithubAccountConnect) -> GithubAccount;
    #[call(stream = independent, retry = never)]
    fn github_account_disconnect(request: github_accounts::GithubAccountDisconnect) -> GithubAccount;
    #[call(stream = independent, retry = never)]
    fn github_login_preview(request: github_accounts::GithubLoginPreview) -> github_accounts::GithubLoginTargets;
    #[call(stream = independent, retry = never)]
    fn project_github_set(request: github_accounts::ProjectGithubSet) -> Project;
    #[call(stream = independent, retry = never)]
    fn github_account_set_default(request: github_accounts::GithubAccountSetDefault) -> HubSettings;
    #[call(stream = independent, retry = never)]
    fn github_sign_in_start(request: github_accounts::GithubSignInStart) -> GithubSignIn;
    #[call(stream = independent, retry = never)]
    fn github_sign_in_cancel(request: github_accounts::GithubSignInCancel) -> GithubSignIn;
    #[call(stream = independent, retry = safe, unit)]
    fn hub_gh_login(request: github_accounts::HubGhLogin) -> GhLogin;
    #[call(stream = independent, retry = safe, unit)]
    fn hub_machine_logins(request: github_accounts::HubMachineLogins) -> MachineLogins;
    #[call(stream = independent, retry = never, unit)]
    fn github_account_connect_gh(request: github_accounts::GithubAccountConnectGh) -> GithubAccount;

    #[call(stream = independent, retry = never)]
    fn github_app_manifest_write(request: github_apps::GithubAppManifestWrite) -> github_apps::GithubAppManifest;
    #[call(stream = independent, retry = never)]
    fn github_app_make(request: github_apps::GithubAppMake) -> GithubApp;
    #[call(stream = independent, retry = never)]
    fn github_app_installations_connect(request: github_apps::GithubAppInstallationsConnect) -> GithubApp;
    #[call(stream = independent, retry = never)]
    fn github_app_remove(request: github_apps::GithubAppRemove) -> GithubApp;

    #[call(stream = independent, retry = never)]
    fn tool_server_check(request: tool_server_checks::ToolServerCheck) -> tool_server_checks::ToolServerChecked;

    #[call(stream = independent, retry = safe)]
    fn tool_server_add(request: tool_servers::ToolServerAdd) -> crate::model::ToolServer;
    #[call(stream = independent, retry = never)]
    fn tool_server_edit(request: tool_servers::ToolServerEdit) -> crate::model::ToolServer;
    #[call(stream = independent, retry = never)]
    fn tool_server_remove(request: tool_servers::ToolServerRemove) -> crate::model::ToolServer;

    #[call(stream = independent, retry = never)]
    fn tool_sign_in_start(request: tool_sign_ins::ToolSignInStart) -> tool_sign_ins::ToolSignInBegun;
    #[call(stream = independent, retry = never)]
    fn tool_sign_in_finish(request: tool_sign_ins::ToolSignInFinish) -> crate::model::ToolServer;
    #[call(stream = independent, retry = never)]
    fn tool_sign_in_cancel(request: tool_sign_ins::ToolSignInCancel) -> ();

    #[call(stream = independent, retry = safe)]
    fn workspace_files(request: files::WorkspaceFiles) -> WorktreeFiles;
    #[call(stream = independent, retry = safe)]
    fn workspace_folder_read(request: files::WorkspaceFolderRead) -> WorktreeFiles;
    #[call(stream = independent, retry = safe)]
    fn workspace_file_open_at(request: files::WorkspaceFileOpenAt) -> FileOpened;

    #[call(stream = independent, retry = durable(client_msg_id, id))]
    fn session_queue(request: queue::SessionQueue) -> Session;
    #[call(stream = independent, retry = durable)]
    fn session_change_queued(request: queue::SessionChangeQueued) -> Session;
    #[call(stream = independent, retry = durable)]
    fn session_unqueue(request: queue::SessionUnqueue) -> Session;
    #[call(stream = independent, retry = never)]
    fn session_send_queued(request: queue::SessionSendQueued) -> Session;

    #[call(stream = independent, retry = never)]
    fn session_decide(request: agent::SessionDecide) -> ();
    #[call(stream = independent, retry = never)]
    fn session_cancel(request: agent::SessionCancel) -> ();
    #[call(stream = independent, retry = durable(client_msg_id, id))]
    fn session_compact(request: agent::SessionCompact) -> ();
    #[call(stream = independent, retry = never)]
    fn session_goal(request: agent::SessionGoal) -> ();
    #[call(stream = independent, retry = never)]
    fn session_reload_tool_server(request: agent::SessionReloadToolServer) -> ();

    #[call(stream = independent, retry = durable)]
    fn session_switch_agent(request: sessions::SessionSwitchAgent) -> Session;
    #[call(stream = independent, retry = durable)]
    fn session_configure(request: sessions::SessionConfigure) -> Session;
    #[call(stream = independent, retry = durable)]
    fn session_close(request: sessions::SessionClose) -> Session;
    #[call(stream = independent, retry = durable)]
    fn session_reopen(request: sessions::SessionReopen) -> Session;
    #[call(stream = independent, retry = durable)]
    fn session_mark_read(request: sessions::SessionMarkRead) -> Session;
    #[call(stream = independent, retry = durable)]
    fn session_mark_unread(request: sessions::SessionMarkUnread) -> Session;

    #[call(stream = independent, retry = never)]
    fn session_conversation_start(request: conversation::SessionConversationStart) -> Session;
    #[call(stream = independent, retry = never)]
    fn session_conversation_end(request: conversation::SessionConversationEnd) -> Session;
    #[call(stream = independent, retry = never)]
    fn session_reply_heard(request: conversation::SessionReplyHeard) -> ();
    #[call(stream = independent, retry = never)]
    fn session_speaking(request: conversation::SessionSpeaking) -> ();

    #[call(stream = independent, retry = safe)]
    fn session_call_off_wait(request: waits::SessionCallOffWait) -> Session;

    #[call(stream = independent, retry = durable)]
    fn session_draft(request: drafts::SessionDraft) -> Session;
    #[call(stream = independent, retry = durable)]
    fn session_decision_draft(request: drafts::SessionDecisionDraft) -> Session;
    #[call(stream = independent, retry = durable)]
    fn chat_question_draft(request: drafts::ChatQuestionDraft) -> OpenQuestion;
    #[call(stream = independent, retry = durable)]
    fn chat_question_answer(request: drafts::ChatQuestionAnswers) -> ();
    #[call(stream = independent, retry = durable)]
    fn workspace_comment_draft(request: drafts::WorkspaceCommentDraft) -> Workspace;
    #[call(stream = independent, retry = durable)]
    fn new_workspace_draft_keep(request: drafts::NewWorkspaceDraftKeep) -> NewWorkspaceDraft;
    #[call(stream = independent, retry = safe)]
    fn new_workspace_draft_file_remove(request: drafts::NewWorkspaceDraftFileRemove) -> ();

    #[call(stream = independent, retry = keyed(client_request_id))]
    fn new_workspace_create(request: new_workspace::NewWorkspaceCreate) -> new_workspace::NewWorkspaceMade;

    #[call(stream = independent, retry = durable)]
    fn session_rename(request: sessions::SessionRename) -> Session;

    #[call(stream = independent, retry = safe)]
    fn terminal_open(request: terminals::TerminalOpen) -> Terminal;
    #[call(stream = independent, retry = safe)]
    fn terminal_rows(request: terminals::TerminalRows) -> TerminalRowsReply;
    #[call(stream = independent, retry = safe)]
    fn terminal_bounds(request: terminals::TerminalBounds) -> TerminalBoundsReply;
    #[call(stream = independent, retry = safe)]
    fn terminal_text(request: terminals::TerminalText) -> TerminalTextReply;

    #[call(stream = transfer, retry = safe)]
    fn workspace_diff(request: workspaces::WorkspaceDiff) -> GitDiff;
    #[call(stream = transfer, retry = safe)]
    fn workspace_file_diff(request: workspaces::WorkspaceFileDiff) -> FileDiff;

    #[call(stream = transfer, retry = safe)]
    fn session_read(request: log::SessionRead) -> log::Events;
    #[call(stream = transfer, retry = safe)]
    fn session_read_places(request: log::SessionReadPlaces) -> log::PlacedEvents;

    #[call(stream = transfer, retry = safe)]
    fn attachment_add(request: attachments::AttachmentAdd) -> Attachment;
    #[call(stream = transfer, retry = safe)]
    fn attachment_read(request: attachments::AttachmentRead) -> attachments::AttachmentData;
    #[call(stream = transfer, retry = safe)]
    fn attachment_read_range(request: attachments::AttachmentReadRange) -> FileRange;

    #[call(stream = transfer, retry = safe)]
    fn workspace_file_read(request: files::WorkspaceFileRead) -> FileContents;
    #[call(stream = transfer, retry = safe)]
    fn workspace_file_read_at(request: files::WorkspaceFileReadAt) -> FileContents;
    #[call(stream = transfer, retry = safe)]
    fn workspace_file_pages(request: files::WorkspaceFilePages) -> FilePages;
    #[call(stream = transfer, retry = safe)]
    fn workspace_file_read_range(request: files::WorkspaceFileReadRange) -> FileRange;
    #[call(stream = transfer, retry = never)]
    fn workspace_file_patch(request: files::WorkspaceFilePatch) -> FilePatched;

    #[call(stream = transfer, retry = safe)]
    fn new_workspace_draft_file_add(request: drafts::NewWorkspaceDraftFileAdd) -> Attachment;
    #[call(stream = transfer, retry = safe)]
    fn new_workspace_draft_file_read(request: drafts::NewWorkspaceDraftFileRead) -> attachments::AttachmentData;
}
