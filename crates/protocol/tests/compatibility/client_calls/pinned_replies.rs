//! Pins each reply's `result`, as `pinned` does each request's `method`.

use std::path::Path;

use protocol::client::ClientResponse;

use super::pinned::method;

macro_rules! pinned {
    ($($file:literal => [$($variant:ident $(($fields:tt))?),* $(,)?]),* $(,)?) => {
        #[expect(dead_code, reason = "only built, so that a reply with no row in it doesn't build")]
        fn listed(reply: &ClientResponse) -> &'static str {
            match reply {
                $($(ClientResponse::$variant $(($fields))? => stringify!($variant),)*)*
            }
        }

        const PINNED: &[(&str, &str)] = &[$($((stringify!($variant), $file),)*)*];
    };
}

pinned! {
    "client_calls/session_requests.rs" => [TranscriptGroups(_), Preview(_)],
    "client_calls/devices.rs" => [Devices(_), Pairing(_), Device(_)],
    "client_calls/projects.rs" => [ProjectFolder(_), RepositoryOwners(_), ProjectAddition(_), MachineInfo(_), BuildLog(_)],
    "client_calls/hub_settings.rs" => [HubSettings(_)],
    "client_calls/replies.rs" => [
        Hello(_), Ok, HubStatus(_), NewWorkspaceDraft(_), NewWorkspaceMade(_), Repo(_), Repos(_),
        Agents(_), Workspace(_), Workspaces(_), GitStatus(_), GitDiff(_), SetupLog(_), PullRequest(_),
        Comment(_), Comments(_), Session(_), Sessions(_), Events(_), PlacedEvents(_),
        Prompts(_), Compactions(_), Found(_), PromptRecorded(_), Attachment(_), AttachmentData(_), AttachmentLocation(_),
        Account(_), GithubAccount(_), GithubSignIn(_), GhLogin(_), MachineLogins(_), GithubLoginTargets(_), WorktreeFiles(_), FileContents(_),
        FileOpened(_), FilePages(_), FileRange(_),
    ],
    "client_calls/sending.rs" => [PromptSent(_)],
    "client_calls/file_diffs.rs" => [FileDiff(_)],
    "client_calls/file_patches.rs" => [FilePatched(_)],
    "client_calls/linked_repos.rs" => [GithubRepositories(_)],
    "client_calls/github_apps.rs" => [GithubApp(_), GithubAppManifest(_)],
    "client_calls/tool_server_checks.rs" => [ToolServerChecked(_)],
    "client_calls/tool_server_saves.rs" => [ToolServerSaved(_)],
    "client_calls/tool_servers.rs" => [ToolServer(_)],
    "client_calls/account_sign_ins.rs" => [AccountSignInBegun(_), AccountSignInEnded(_)],
    "client_calls/tool_sign_ins.rs" => [ToolSignInBegun(_)],
    "proposals.rs" => [Proposal(_), ProposalRevisions(_)],
    "questions.rs" => [OpenQuestion(_)],
    "references.rs" => [References(_)],
    "terminals.rs" => [Terminal(_), TerminalRows(_)],
    "terminal_text.rs" => [TerminalBounds(_), TerminalText(_)],
    "terminal_fit.rs" => [TerminalFit(_)],
    "model_lists.rs" => [ModelList(_)],
    "subscribe.rs" => [Subscribed(_)],
}

#[test]
fn every_reply_has_its_result_spelled_out_where_its_row_says() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/compatibility");
    let mut missing = Vec::new();

    for &(variant, file) in PINNED {
        let result = method(variant);
        let spelled_out = std::fs::read_to_string(tests.join(file)).unwrap();
        if !spelled_out.contains(&format!(r#""result":"{result}""#)) {
            missing.push(format!("{variant} in {file}"));
        }
    }

    assert!(missing.is_empty(), "no reply's result spelled out as each row says: {missing:?}");
}
