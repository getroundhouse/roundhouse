//! The table is a `match` with no arm for any request but those it lists, so a request added to `ClientRequest` doesn't
//! build until it's given a row, and its row fails until the file it names spells the request out.

use std::path::Path;

use protocol::client::ClientRequest;
use protocol::frame;

/// Makes `listed` and `PINNED` from the same rows, so neither can leave out a request the other has.
macro_rules! pinned {
    ($($file:literal => [$($variant:ident $(($fields:tt))?),* $(,)?]),* $(,)?) => {
        #[expect(dead_code, reason = "only built, so that a request with no row in it doesn't build")]
        fn listed(request: &ClientRequest) -> &'static str {
            match request {
                $($(ClientRequest::$variant $(($fields))? => stringify!($variant),)*)*
                // What a newer client asks, which `a_request_from_a_newer_client_still_decodes_with_its_id` pins.
                ClientRequest::Unknown => "Unknown",
            }
        }

        const PINNED: &[(&str, &str)] = &[$($((stringify!($variant), $file),)*)*];
    };
}

pinned! {
    "client_calls/account_sign_ins.rs" => [AccountSignInStart(_), AccountSignInFinish(_), AccountSignInCancel(_)],
    "client_calls/devices.rs" => [PairingStart, PairingWait(_), DeviceList, DeviceRevoke(_)],
    "client_calls/hub_settings.rs" => [HubConfigure(_)],
    "client_calls/projects.rs" => [ChangeProvider(_), SaveWorkspaceScripts(_), MachineInfo(_), ChooseLocalCli(_), ChangeMachine(_),ReadBuildLog(_),StartImageSetup(_), ProjectAdd(_), ChangeProject(_), ChangeArchive(_), ProjectRename(_), CheckProjectFolder(_), ProjectProgress(_), ListRepositoryOwners(_)],
    "client_calls/requests.rs" => [
        Hello(_), HubStatus, HubShutdown, HubShutdownIfIdle, HubRestart, HubUpdateTo(_), ClientInUse(_),
        RepoAdd(_),
        RepoList, AgentList, ModelsFor(_), AccountConnect(_),
        AccountSetDefault(_), AccountSetAutomatic(_), AccountDisconnect(_), AccountSetReserve(_),
        GithubAccountConnect(_), GithubAccountDisconnect(_),
        ProjectGithubSet(_), GithubLoginPreview(_), GithubAccountSetDefault(_), GithubSignInStart(_), GithubSignInCancel(_), HubGhLogin, HubMachineLogins,
        GithubAccountConnectGh,
        WorkspaceCreate(_), WorkspaceList(_),
        WorkspaceArchive(_), WorkspaceRestore(_), WorkspaceRename(_), WorkspaceRegenerateTitle(_), WorkspaceStatus(_),
        WorkspaceDiff(_), WorkspaceSetupLog(_), WorkspaceRerunSetup(_), WorkspacePullRequest(_),
        WorkspaceCommentDraft(_), CommentAdd(_), CommentList(_), CommentEdit(_), CommentDelete(_), WorkspaceFiles(_),
        WorkspaceFolderRead(_), WorkspaceFileRead(_), WorkspaceFileReadAt(_), WorkspaceFileOpenAt(_),
        WorkspaceFilePages(_), WorkspaceFileReadRange(_),
    ],
    "client_calls/session_requests.rs" => [
        SessionCreate(_), SessionEnsure(_), SessionList(_), SessionGet(_), SessionSwitchAgent(_), SessionConfigure(_), SessionClose(_),
        SessionReopen(_), SessionMarkRead(_), SessionMarkUnread(_), SessionConversationStart(_),
        SessionConversationEnd(_), SessionRename(_),
        SessionCallOffWait(_), SessionAssignAccount(_), SessionRestartAgent(_), SessionRead(_), SessionPromptList(_), SessionCompactionList(_),
        SessionFind(_), TranscriptSearch(_), TranscriptPreview(_), SessionReadPlaces(_), SessionPrompt(_), SessionQueue(_), SessionChangeQueued(_), SessionUnqueue(_),
        SessionSendQueued(_), SessionDecide(_), SessionCancel(_), SessionCompact(_), SessionGoal(_), SessionReloadToolServer(_), AttachmentAdd(_),
        AttachmentRead(_), AttachmentReadRange(_), AttachmentLocate(_), AttachmentRemove(_), SessionDraft(_), SessionDecisionDraft(_),
        ChatQuestionDraft(_), ChatQuestionAnswer(_), NewWorkspaceDraftKeep(_),
        NewWorkspaceDraftFileAdd(_), NewWorkspaceDraftFileRead(_), NewWorkspaceDraftFileRemove(_),
        NewWorkspaceCreate(_),
    ],
    "client_calls/sending.rs" => [SessionSend(_)],
    "client_calls/file_diffs.rs" => [WorkspaceFileDiff(_)],
    "client_calls/file_patches.rs" => [WorkspaceFilePatch(_)],
    "client_calls/linked_repos.rs" => [RepoAddLinked(_), GithubRepositoryList(_)],
    "client_calls/github_apps.rs" => [
        GithubAppManifestWrite(_), GithubAppMake(_), GithubAppInstallationsConnect(_), GithubAppRemove(_),
    ],
    "client_calls/tool_server_checks.rs" => [ToolServerCheck(_)],
    "client_calls/tool_server_saves.rs" => [ToolServerSave(_), ToolServerSaveCancel(_)],
    "client_calls/tool_servers.rs" => [ToolServerAdd(_), ToolServerEdit(_), ToolServerRemove(_)],
    "client_calls/tool_sign_ins.rs" => [ToolSignInStart(_), ToolSignInFinish(_), ToolSignInCancel(_)],
    "replies_heard.rs" => [SessionReplyHeard(_), SessionSpeaking(_)],
    "proposals.rs" => [ProposalAnswer(_), ProposalReply(_), ProposalAnotherRound(_), ProposalRevisionsRead(_)],
    "references.rs" => [ReferencesRead(_)],
    "subscribe.rs" => [Subscribe(_)],
    "terminals.rs" => [TerminalOpen(_), TerminalRows(_), TerminalClose(_)],
    "terminal_typed.rs" => [TerminalTyped(_)],
    "terminal_text.rs" => [TerminalBounds(_), TerminalText(_)],
    "terminal_fit.rs" => [TerminalFit(_)],
}

/// As serde's `snake_case` makes it from the variant's name.
pub(super) fn method(variant: &str) -> String {
    let mut method = String::new();
    for (at, letter) in variant.char_indices() {
        if letter.is_uppercase() && at > 0 {
            method.push('_');
        }
        method.push(letter.to_ascii_lowercase());
    }
    method
}

#[test]
fn every_request_has_its_form_spelled_out_where_its_row_says() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/compatibility");
    let mut missing = Vec::new();

    for &(variant, file) in PINNED {
        let method = method(variant);
        let known = frame::decode::<ClientRequest>(format!(r#"{{"method":"{method}"}}"#).as_bytes());
        assert!(!matches!(known, Ok(ClientRequest::Unknown)), "{variant} isn't `{method}` on the wire");
        let spelled_out = std::fs::read_to_string(tests.join(file)).unwrap();
        if !spelled_out.contains(&format!(r#""method":"{method}""#)) {
            missing.push(format!("{variant} in {file}"));
        }
    }

    assert!(missing.is_empty(), "no request spelled out as each row says: {missing:?}");
}
