use protocol::client::ClientRequest;

/// What a token's connection may not ask: stopping the hub, and choosing which devices can reach it. Every other client
/// may. Every request is listed, so a new one has to be decided here.
#[expect(
    clippy::too_many_lines,
    reason = "every request is classified explicitly so new requests cannot accidentally expose local administration"
)]
pub(super) fn local_only(request: &ClientRequest) -> bool {
    use ClientRequest as R;
    match request {
        R::PairingStart
        | R::PairingWait(..)
        | R::DeviceList
        | R::DeviceRevoke(..)
        | R::HubStatus
        | R::HubShutdown
        | R::HubShutdownIfIdle
        | R::HubRestart => true,
        // A hub installed as a service is used from other machines, so any paired device can update it, which
        // restarts it, as `docs/spec/hubs.md` says.
        R::HubUpdateTo(..)
        | R::Pair(..)
        | R::Authenticate(..)
        | R::Hello(..)
        | R::HubConfigure(..)
        | R::RepoAdd(..)
        | R::RepoAddLinked(..)
        | R::GithubRepositoryList(..)
        | R::RepoList
        | R::ModelsFor(_)
        | R::AgentList
        | R::WorkspaceCreate(..)
        | R::WorkspaceList(..)
        | R::WorkspaceArchive(..)
        | R::WorkspaceRestore(..)
        | R::WorkspaceRename(..)
        | R::WorkspaceRegenerateTitle(..)
        | R::WorkspaceStatus(..)
        | R::WorkspaceDiff(..)
        | R::WorkspaceFileDiff(..)
        | R::WorkspaceSetupLog(..)
        | R::WorkspaceRerunSetup(..)
        | R::WorkspacePullRequest(..)
        | R::ReferencesRead(..)
        | R::CommentAdd(..)
        | R::CommentList(..)
        | R::CommentEdit(..)
        | R::CommentDelete(..)
        | R::SessionCreate(..)
        | R::SessionEnsure(..)
        | R::SessionList(..)
        | R::SessionGet(..)
        | R::SessionRead(..)
        | R::SessionPromptList(..)
        | R::SessionCompactionList(..)
        | R::SessionFind(..)
        | R::ProposalAnswer(..)
        | R::ProposalAnotherRound(..)
        | R::ProposalRevisionsRead(..)
        | R::SessionReadPlaces(..)
        | R::SessionPrompt(..)
        | R::AttachmentAdd(..)
        | R::AttachmentRead(..)
        | R::AttachmentReadRange(..)
        | R::AttachmentRemove(..)
        | R::SessionAssignAccount(..)
        | R::AccountConnect(..)
        | R::AccountSetDefault(..)
        | R::AccountSetAutomatic(..)
        | R::AccountDisconnect(..)
        | R::AccountSetReserve(..)
        | R::GithubAccountConnect(..)
        | R::GithubAccountConnectGh
        | R::HubGhLogin
        | R::HubMachineLogins
        | R::GithubAccountDisconnect(..)
        | R::GithubAccountSetDefault(..)
        | R::GithubSignInStart(..)
        | R::GithubSignInCancel(..)
        | R::GithubAppManifestWrite(..)
        | R::GithubAppMake(..)
        | R::GithubAppInstallationsConnect(..)
        | R::GithubAppRemove(..)
        | R::ToolServerCheck(..)
        | R::ToolServerSave(..)
        | R::ToolServerSaveCancel(..)
        | R::ToolServerAdd(..)
        | R::ToolServerEdit(..)
        | R::ToolServerRemove(..)
        | R::ToolSignInStart(..)
        | R::ToolSignInFinish(..)
        | R::ToolSignInCancel(..)
        | R::WorkspaceFiles(..)
        | R::WorkspaceFolderRead(..)
        | R::WorkspaceFileRead(..)
        | R::WorkspaceFileReadAt(..)
        | R::WorkspaceFileOpenAt(..)
        | R::WorkspaceFilePages(..)
        | R::WorkspaceFileReadRange(..)
        | R::SessionQueue(..)
        | R::SessionChangeQueued(..)
        | R::SessionUnqueue(..)
        | R::SessionSendQueued(..)
        | R::SessionDecide(..)
        | R::SessionCancel(..)
        | R::SessionCompact(..)
        | R::SessionReloadToolServer(..)
        | R::SessionConfigure(..)
        | R::SessionClose(..)
        | R::SessionReopen(..)
        | R::SessionMarkRead(..)
        | R::SessionMarkUnread(..)
        | R::SessionConversationStart(..)
        | R::SessionConversationEnd(..)
        | R::SessionReplyHeard(..)
        | R::SessionSpeaking(..)
        | R::SessionCallOffWait(..)
        | R::SessionDraft(..)
        | R::SessionDecisionDraft(..)
        | R::WorkspaceCommentDraft(..)
        | R::NewWorkspaceDraftKeep(..)
        | R::NewWorkspaceDraftFileAdd(..)
        | R::NewWorkspaceDraftFileRead(..)
        | R::NewWorkspaceDraftFileRemove(..)
        | R::NewWorkspaceCreate(..)
        | R::SessionRename(..)
        | R::TerminalOpen(..)
        | R::TerminalRows(..)
        | R::TerminalBounds(..)
        | R::TerminalText(..)
        | R::TerminalTyped(..)
        | R::TerminalFit(..)
        | R::TerminalClose(..)
        | R::Subscribe(..)
        | R::Unknown => false,
    }
}
