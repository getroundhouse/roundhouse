use protocol::client::{
    ClientRequest, Hello, accounts, admin, comments, drafts, files, github_accounts, records, workspaces,
};
use protocol::frame;
use protocol::model::{AgentKind, CommentDraft, DiffSide, GithubToken, LoginToken, Reserve};

use super::asked;

#[test]
fn every_request_of_the_hub_itself_or_for_its_records_keeps_its_form() {
    let ranges = ClientRequest::Hello(Hello {
        rrpc: protocol::client::Rrpc::default(),
        durable_retries_v1: false,
        streams: false,
        protocol_version: 4,
        client: "c".into(),
        oldest_protocol_version: Some(3),
        device: None,
    });
    asked(ranges, r#"{"method":"hello","protocol_version":4,"client":"c","oldest_protocol_version":3}"#);
    asked(ClientRequest::HubStatus, r#"{"method":"hub_status"}"#);
    asked(ClientRequest::HubShutdown, r#"{"method":"hub_shutdown"}"#);
    asked(ClientRequest::HubShutdownIfIdle, r#"{"method":"hub_shutdown_if_idle"}"#);
    asked(ClientRequest::HubRestart, r#"{"method":"hub_restart"}"#);
    let update = admin::HubUpdateTo { version: "0.1.9".into() };
    asked(ClientRequest::HubUpdateTo(update), r#"{"method":"hub_update_to","version":"0.1.9"}"#);
    asked(
        ClientRequest::ClientInUse(admin::ClientInUse { in_use: false }),
        r#"{"method":"client_in_use","in_use":false}"#,
    );
    asked(ClientRequest::AgentList, r#"{"method":"agent_list"}"#);
    asked(
        ClientRequest::ModelsFor(admin::ModelsFor {
            agent: AgentKind::Codex,
            target: admin::ModelTarget::Project("r".into()),
            again: false,
        }),
        r#"{"method":"models_for","agent":"codex","target":{"project":"r"}}"#,
    );
    asked(
        ClientRequest::ModelsFor(admin::ModelsFor {
            agent: AgentKind::Codex,
            target: admin::ModelTarget::Session("s".into()),
            again: true,
        }),
        r#"{"method":"models_for","agent":"codex","target":{"session":"s"},"again":true}"#,
    );
    asked(ClientRequest::RepoAdd(records::RepoAdd { path: "/r".into() }), r#"{"method":"repo_add","path":"/r"}"#);
    asked(ClientRequest::RepoList, r#"{"method":"repo_list"}"#);
}

#[test]
fn every_request_about_an_agents_login_keeps_its_form() {
    let connect = |account: Option<&str>| {
        ClientRequest::AccountConnect(accounts::AccountConnect {
            agent: AgentKind::Claude,
            name: "Work".into(),
            token: LoginToken::new("a-made-up-token"),
            account: account.map(Into::into),
        })
    };
    asked(connect(None), r#"{"method":"account_connect","agent":"claude","name":"Work","token":"a-made-up-token"}"#);
    asked(
        connect(Some("claude-1")),
        r#"{"method":"account_connect","agent":"claude","name":"Work","token":"a-made-up-token","account":"claude-1"}"#,
    );
    asked(
        ClientRequest::AccountSetDefault(accounts::AccountSetDefault {
            agent: AgentKind::Claude,
            account: "claude-1".into(),
        }),
        r#"{"method":"account_set_default","agent":"claude","account":"claude-1"}"#,
    );
    asked(
        ClientRequest::AccountSetAutomatic(accounts::AccountSetAutomatic { agent: AgentKind::Claude }),
        r#"{"method":"account_set_automatic","agent":"claude"}"#,
    );
    asked(
        ClientRequest::AccountDisconnect(accounts::AccountDisconnect { id: "claude-1".into() }),
        r#"{"method":"account_disconnect","id":"claude-1"}"#,
    );
    asked(
        ClientRequest::AccountSetReserve(accounts::AccountSetReserve {
            account: "claude-1".into(),
            reserve: Reserve::new(25),
        }),
        r#"{"method":"account_set_reserve","account":"claude-1","reserve":25}"#,
    );
    asked(
        ClientRequest::AccountSetReserve(accounts::AccountSetReserve { account: "claude-1".into(), reserve: None }),
        r#"{"method":"account_set_reserve","account":"claude-1"}"#,
    );
}

#[test]
fn every_request_about_a_github_account_keeps_its_form() {
    let connect = |id: Option<&str>| {
        ClientRequest::GithubAccountConnect(github_accounts::GithubAccountConnect {
            token: GithubToken::new("a-made-up-token"),
            id: id.map(Into::into),
        })
    };
    asked(connect(None), r#"{"method":"github_account_connect","token":"a-made-up-token"}"#);
    asked(connect(Some("g")), r#"{"method":"github_account_connect","token":"a-made-up-token","id":"g"}"#);
    asked(
        ClientRequest::GithubAccountDisconnect(github_accounts::GithubAccountDisconnect { id: "g".into() }),
        r#"{"method":"github_account_disconnect","id":"g"}"#,
    );
    asked(
        ClientRequest::GithubLoginPreview(github_accounts::GithubLoginPreview::Project {
            project: "p".into(),
            account: None,
        }),
        r#"{"method":"github_login_preview","change":"project","project":"p","account":null}"#,
    );
    asked(
        ClientRequest::ProjectGithubSet(github_accounts::ProjectGithubSet {
            project: "p".into(),
            expected: protocol::model::Rev::new(8),
            account: Some("g".into()),
            apply_to: vec![],
        }),
        r#"{"method":"project_github_set","project":"p","expected":8,"account":"g"}"#,
    );
    asked(
        ClientRequest::GithubLoginPreview(github_accounts::GithubLoginPreview::Account { account: "g".into() }),
        r#"{"method":"github_login_preview","change":"account","account":"g"}"#,
    );
    asked(
        ClientRequest::GithubAccountSetDefault(github_accounts::GithubAccountSetDefault {
            account: Some("g".into()),
            apply_to: vec!["w".into()],
        }),
        r#"{"method":"github_account_set_default","account":"g","apply_to":["w"]}"#,
    );
    let default = |account: Option<&str>| {
        ClientRequest::GithubAccountSetDefault(github_accounts::GithubAccountSetDefault {
            apply_to: Vec::new(),
            account: account.map(Into::into),
        })
    };
    asked(default(Some("g")), r#"{"method":"github_account_set_default","account":"g"}"#);
    asked(default(None), r#"{"method":"github_account_set_default","account":null}"#);
    asked(
        ClientRequest::GithubSignInStart(github_accounts::GithubSignInStart { id: "s".into() }),
        r#"{"method":"github_sign_in_start","id":"s"}"#,
    );
    asked(
        ClientRequest::GithubSignInCancel(github_accounts::GithubSignInCancel { id: "s".into() }),
        r#"{"method":"github_sign_in_cancel","id":"s"}"#,
    );
    asked(ClientRequest::HubGhLogin, r#"{"method":"hub_gh_login"}"#);
    asked(ClientRequest::HubMachineLogins, r#"{"method":"hub_machine_logins"}"#);
    asked(ClientRequest::GithubAccountConnectGh, r#"{"method":"github_account_connect_gh"}"#);
}

#[test]
fn every_request_about_a_workspace_keeps_its_form() {
    let create = ClientRequest::WorkspaceCreate(workspaces::WorkspaceCreate {
        repository_id: None,
        project_id: "r".into(),
        name: Some("aspen".into()),
        base_ref: None,
        client_request_id: Some("q".into()),
        provider: None,
    });
    asked(
        create,
        r#"{"method":"workspace_create","repo_id":"r","name":"aspen","base_ref":null,"client_request_id":"q"}"#,
    );
    asked(
        ClientRequest::WorkspaceList(workspaces::WorkspaceList { include_archived: true }),
        r#"{"method":"workspace_list","include_archived":true}"#,
    );
    asked(
        ClientRequest::WorkspaceArchive(workspaces::WorkspaceArchive { id: "w".into(), force: false }),
        r#"{"method":"workspace_archive","id":"w","force":false}"#,
    );
    asked(
        ClientRequest::WorkspaceRestore(workspaces::WorkspaceRestore { id: "w".into() }),
        r#"{"method":"workspace_restore","id":"w"}"#,
    );
    asked(
        ClientRequest::WorkspaceRename(workspaces::WorkspaceRename { id: "w".into(), title: "Login".into() }),
        r#"{"method":"workspace_rename","id":"w","title":"Login"}"#,
    );
    asked(
        ClientRequest::WorkspaceRegenerateTitle(workspaces::WorkspaceRegenerateTitle { id: "w".into() }),
        r#"{"method":"workspace_regenerate_title","id":"w"}"#,
    );
    asked(
        ClientRequest::WorkspaceStatus(workspaces::WorkspaceStatus { id: "w".into() }),
        r#"{"method":"workspace_status","id":"w"}"#,
    );
    asked(
        ClientRequest::WorkspaceDiff(workspaces::WorkspaceDiff { id: "w".into() }),
        r#"{"method":"workspace_diff","id":"w"}"#,
    );
    asked(
        ClientRequest::WorkspaceSetupLog(workspaces::WorkspaceSetupLog { id: "w".into() }),
        r#"{"method":"workspace_setup_log","id":"w"}"#,
    );
    asked(
        ClientRequest::WorkspaceRerunSetup(workspaces::WorkspaceRerunSetup { id: "w".into() }),
        r#"{"method":"workspace_rerun_setup","id":"w"}"#,
    );
    asked(
        ClientRequest::WorkspacePullRequest(workspaces::WorkspacePullRequest { id: "w".into() }),
        r#"{"method":"workspace_pull_request","id":"w"}"#,
    );
    let comment =
        CommentDraft { path: "a.rs".into(), side: DiffSide::New, line: 3, editing: None, text: "why?".into() };
    asked(
        ClientRequest::WorkspaceCommentDraft(drafts::WorkspaceCommentDraft { id: "w".into(), draft: Some(comment) }),
        r#"{"method":"workspace_comment_draft","id":"w","draft":{"path":"a.rs","side":"new","line":3,"text":"why?"}}"#,
    );
}

#[test]
fn every_request_about_a_comment_keeps_its_form() {
    let add = ClientRequest::CommentAdd(comments::CommentAdd {
        workspace_id: "w".into(),
        path: "a.rs".into(),
        side: DiffSide::Old,
        line: 3,
        text: "why?".into(),
        client_request_id: None,
    });
    asked(
        add,
        r#"{"method":"comment_add","workspace_id":"w","path":"a.rs","side":"old","line":3,"text":"why?","client_request_id":null}"#,
    );
    asked(
        ClientRequest::CommentList(comments::CommentList { workspace_id: "w".into() }),
        r#"{"method":"comment_list","workspace_id":"w"}"#,
    );
    asked(
        ClientRequest::CommentEdit(comments::CommentEdit { id: "c".into(), text: "why not?".into() }),
        r#"{"method":"comment_edit","id":"c","text":"why not?"}"#,
    );
    asked(
        ClientRequest::CommentDelete(comments::CommentDelete { id: "c".into() }),
        r#"{"method":"comment_delete","id":"c"}"#,
    );
}

#[test]
fn every_request_about_what_a_workspace_holds_keeps_its_form() {
    asked(
        ClientRequest::WorkspaceFiles(files::WorkspaceFiles { id: "w".into() }),
        r#"{"method":"workspace_files","id":"w"}"#,
    );
    asked(
        ClientRequest::WorkspaceFolderRead(files::WorkspaceFolderRead { id: "w".into(), path: "src".into() }),
        r#"{"method":"workspace_folder_read","id":"w","path":"src"}"#,
    );
    asked(
        ClientRequest::WorkspaceFileRead(files::WorkspaceFileRead { id: "w".into(), path: "a.rs".into() }),
        r#"{"method":"workspace_file_read","id":"w","path":"a.rs"}"#,
    );
    let at = files::WorkspaceFileReadAt { id: "w".into(), commit: "c1".into(), path: "a.rs".into() };
    asked(
        ClientRequest::WorkspaceFileReadAt(at),
        r#"{"method":"workspace_file_read_at","id":"w","commit":"c1","path":"a.rs"}"#,
    );
    let open = files::WorkspaceFileOpenAt { id: "w".into(), commit: "c1".into(), path: "a.rs".into() };
    asked(
        ClientRequest::WorkspaceFileOpenAt(open),
        r#"{"method":"workspace_file_open_at","id":"w","commit":"c1","path":"a.rs"}"#,
    );
    let pages = files::WorkspaceFilePages {
        id: "w".into(),
        commit: "c1".into(),
        path: "a.rs".into(),
        page_lines: 256,
        pages: vec![0, 3],
    };
    asked(
        ClientRequest::WorkspaceFilePages(pages),
        r#"{"method":"workspace_file_pages","id":"w","commit":"c1","path":"a.rs","page_lines":256,"pages":[0,3]}"#,
    );
    let range = files::WorkspaceFileReadRange { id: "w".into(), path: "a.webm".into(), start: 4096, length: 1024 };
    asked(
        ClientRequest::WorkspaceFileReadRange(range),
        r#"{"method":"workspace_file_read_range","id":"w","path":"a.webm","start":4096,"length":1024}"#,
    );
}

#[test]
fn a_request_with_no_fields_reads_with_fields_it_doesnt_know() {
    let read = |form: &str| frame::decode::<ClientRequest>(form.as_bytes()).unwrap();

    assert_eq!(read(r#"{"method":"hub_status","newer":1}"#), ClientRequest::HubStatus);
    assert_eq!(read(r#"{"method":"hub_shutdown","newer":1}"#), ClientRequest::HubShutdown);
    assert_eq!(read(r#"{"method":"hub_shutdown_if_idle","newer":1}"#), ClientRequest::HubShutdownIfIdle);
    assert_eq!(read(r#"{"method":"hub_restart","newer":1}"#), ClientRequest::HubRestart);
    assert_eq!(read(r#"{"method":"agent_list","newer":1}"#), ClientRequest::AgentList);
    assert_eq!(read(r#"{"method":"repo_list","newer":1}"#), ClientRequest::RepoList);
    assert_eq!(read(r#"{"method":"pairing_start","newer":1}"#), ClientRequest::PairingStart);
    assert_eq!(read(r#"{"method":"device_list","newer":1}"#), ClientRequest::DeviceList);
}
