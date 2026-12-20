//! Spelled out, since a worker can outlive the hub that started it, and the next hub can be of another build.

use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment};
use protocol::capability::approvals::{ApprovalMode, Beyond, Unasked};
use protocol::capability::settings::{Effort, Settings};
use protocol::frame;
use protocol::model::{AgentKind, AgentLogin, FilePath, GithubRepositoryName, LoginToken, ModelName, RunId};
use protocol::worker::{
    self, AgentSpec, RepoSource, ToolsToken, WorkerCall, WorkerFrame, WorkerOutcome, WorkerRequest, WorkerResponse,
    WorktreeFolder,
};

use super::keeps_its_form;

fn login() -> AgentLogin {
    AgentLogin { token: LoginToken::new("made-up") }
}

pub(super) fn asked(request: WorkerRequest, form: &str) {
    keeps_its_form(&WorkerCall { id: 7, request }, &format!(r#"{{"id":7,"request":{form}}}"#));
}

pub(super) fn answered(response: WorkerResponse, form: &str) {
    let reply = WorkerFrame::Reply { id: 7, outcome: WorkerOutcome::Response(response) };
    keeps_its_form(&reply, &format!(r#"{{"frame":"reply","id":7,"response":{form}}}"#));
}

#[test]
fn every_request_about_the_connection_keeps_its_form() {
    let hello = WorkerRequest::Hello(worker::Hello {
        durable_retries_v1: false,
        streams: false,
        protocol_version: 4,
        oldest_protocol_version: Some(3),
        metrics_v1: false,
        keep_running_without_hub: true,
    });
    asked(
        hello,
        r#"{"method":"hello","protocol_version":4,"oldest_protocol_version":3,"keep_running_without_hub":true}"#,
    );
    asked(WorkerRequest::Stop, r#"{"method":"stop"}"#);
    asked(WorkerRequest::RunningAgents, r#"{"method":"running_agents"}"#);
    asked(WorkerRequest::Received(worker::Received { through: 12 }), r#"{"method":"received","through":12}"#);
    asked(
        WorkerRequest::ServeTools(worker::ServeTools { port: Some(50_123) }),
        r#"{"method":"serve_tools","port":50123}"#,
    );
    asked(WorkerRequest::ServeTools(worker::ServeTools { port: None }), r#"{"method":"serve_tools"}"#);
}

fn checkout() -> RepoSource {
    RepoSource::Checkout { path: "/r".into() }
}

#[test]
fn every_request_about_the_workspace_keeps_its_form() {
    let names = worker::NamesGitHas { repo_name: "r".into(), source: checkout(), folder: WorktreeFolder::Workspace };
    asked(
        WorkerRequest::NamesGitHas(names),
        r#"{"method":"names_git_has","repo_name":"r","source":{"kind":"checkout","path":"/r"}}"#,
    );
    let prepare = WorkerRequest::PrepareWorkspace(worker::PrepareWorkspace {
        repo_name: "r".into(),
        source: checkout(),
        workspace_name: "aspen".into(),
        branch: "aspen".into(),
        base_ref: None,
        folder: WorktreeFolder::Workspace,
    });
    asked(
        prepare,
        r#"{"method":"prepare_workspace","repo_name":"r","source":{"kind":"checkout","path":"/r"},"workspace_name":"aspen","branch":"aspen","base_ref":null}"#,
    );
    let restore =
        worker::RestoreWorkspace { source: checkout(), path: "/w".into(), branch: "birch".into(), archived: None };
    asked(
        WorkerRequest::RestoreWorkspace(restore),
        r#"{"method":"restore_workspace","source":{"kind":"checkout","path":"/r"},"path":"/w","branch":"birch"}"#,
    );
    let remove = worker::RemoveWorkspace { source: checkout(), path: "/w".into(), force: true, own: None };
    let another = worker::RemoveWorkspace { path: "/c".into(), own: Some("/w".into()), ..remove.clone() };
    asked(
        WorkerRequest::RemoveWorkspace(remove),
        r#"{"method":"remove_workspace","source":{"kind":"checkout","path":"/r"},"path":"/w","force":true}"#,
    );
    asked(
        WorkerRequest::RemoveWorkspace(another),
        r#"{"method":"remove_workspace","source":{"kind":"checkout","path":"/r"},"path":"/c","force":true,"own":"/w"}"#,
    );
    let env = vec![("PORT".to_string(), "55000".to_string())];
    asked(
        WorkerRequest::SetupWorkspace(worker::SetupWorkspace {
            script: None,
            source: checkout(),
            path: "/w".into(),
            env,
        }),
        r#"{"method":"setup_workspace","source":{"kind":"checkout","path":"/r"},"path":"/w","env":[["PORT","55000"]]}"#,
    );
    asked(WorkerRequest::CancelSetup, r#"{"method":"cancel_setup"}"#);
    asked(WorkerRequest::SetupLog(worker::SetupLog { path: "/w".into() }), r#"{"method":"setup_log","path":"/w"}"#);
    // Read without the path too, which a hub of worker protocol 7 won't send.
    let pathless = serde_json::from_str::<WorkerRequest>(r#"{"method":"setup_log"}"#).unwrap();
    assert_eq!(pathless, WorkerRequest::SetupLog(worker::SetupLog { path: String::new() }));
    asked(
        WorkerRequest::ArchiveScript(worker::ArchiveScript {
            script: None,
            source: checkout(),
            path: "/w".into(),
            env: vec![],
        }),
        r#"{"method":"archive_script","source":{"kind":"checkout","path":"/r"},"path":"/w","env":[]}"#,
    );
}

#[test]
fn the_request_that_prepares_a_base_image_keeps_its_form_with_a_script_and_without() {
    let preparing = |script: Option<&str>| {
        let script = script.map(str::to_string);
        WorkerRequest::PrepareBaseImage(worker::PrepareBaseImage {
            repo_name: "r".into(),
            source: checkout(),
            script,
            env: vec![],
        })
    };
    asked(
        preparing(Some("make")),
        r#"{"method":"prepare_base_image","repo_name":"r","source":{"kind":"checkout","path":"/r"},"script":"make","env":[]}"#,
    );
    asked(
        preparing(None),
        r#"{"method":"prepare_base_image","repo_name":"r","source":{"kind":"checkout","path":"/r"},"script":null,"env":[]}"#,
    );
}

#[test]
fn ephemeral_archive_and_restore_requests_keep_their_form() {
    let capture = worker::CaptureArchive { source: checkout(), force: false };
    let capture_forced = worker::CaptureArchive { source: checkout(), force: true };
    asked(
        WorkerRequest::CaptureArchive(capture),
        r#"{"method":"capture_archive","source":{"kind":"checkout","path":"/r"}}"#,
    );
    asked(
        WorkerRequest::CaptureArchive(capture_forced),
        r#"{"method":"capture_archive","source":{"kind":"checkout","path":"/r"},"force":true}"#,
    );
    let archived = worker::ArchivedGit {
        branches: vec![worker::ArchivedBranch { name: "birch".into(), commit: "abc123".into() }],
        bundle: Some(worker::ArchivedBundle::from(b"\0\0\0".as_slice())),
        bundle_omitted: false,
    };
    let restore = worker::RestoreWorkspace {
        source: checkout(),
        path: "/w".into(),
        branch: "birch".into(),
        archived: Some(archived),
    };
    asked(
        WorkerRequest::RestoreWorkspace(restore),
        r#"{"method":"restore_workspace","source":{"kind":"checkout","path":"/r"},"path":"/w","branch":"birch","archived":{"branches":[{"name":"birch","commit":"abc123"}],"bundle":"AAAA"}}"#,
    );
}

#[test]
fn every_request_about_the_worktree_keeps_its_form() {
    asked(
        WorkerRequest::GitStatus(worker::GitStatus { path: "/w".into(), archive_checkout: None }),
        r#"{"method":"git_status","path":"/w"}"#,
    );
    asked(
        WorkerRequest::GitStatus(worker::GitStatus { path: "/w".into(), archive_checkout: Some("/repo".into()) }),
        r#"{"method":"git_status","path":"/w","archive_checkout":"/repo"}"#,
    );
    let diff = WorkerRequest::GitDiff(worker::GitDiff { path: "/w".into(), base_ref: Some("origin/main".into()) });
    asked(diff, r#"{"method":"git_diff","path":"/w","base_ref":"origin/main"}"#);
    asked(
        WorkerRequest::WatchBranches(worker::WatchBranches { path: "/w".into() }),
        r#"{"method":"watch_branches","path":"/w"}"#,
    );
    let data = AttachmentBytes::new(b"ok".to_vec());
    let write =
        WorkerRequest::AttachmentWrite(worker::AttachmentWrite { path: "/w".into(), name: "build.log".into(), data });
    asked(write, r#"{"method":"attachment_write","path":"/w","name":"build.log","data":"b2s="}"#);
    asked(WorkerRequest::ListFiles(worker::ListFiles { path: "/w".into() }), r#"{"method":"list_files","path":"/w"}"#);
    let folder = WorkerRequest::FolderRead(worker::FolderRead { path: "/w".into(), folder: "target".into() });
    asked(folder, r#"{"method":"folder_read","path":"/w","folder":"target"}"#);
    let file = WorkerRequest::FileRead(worker::FileRead { path: "/w".into(), file: "a.rs".into() });
    asked(file, r#"{"method":"file_read","path":"/w","file":"a.rs"}"#);
    let file = FilePath::Outside { absolute: "/notes.md".into() };
    asked(
        WorkerRequest::FileRead(worker::FileRead { path: "/w".into(), file }),
        r#"{"method":"file_read","path":"/w","file":{"absolute":"/notes.md"}}"#,
    );
    let at =
        WorkerRequest::FileReadAt(worker::FileReadAt { path: "/w".into(), commit: "c1".into(), file: "a.rs".into() });
    asked(at, r#"{"method":"file_read_at","path":"/w","commit":"c1","file":"a.rs"}"#);
    let open =
        WorkerRequest::FileOpenAt(worker::FileOpenAt { path: "/w".into(), commit: "c1".into(), file: "a.rs".into() });
    asked(open, r#"{"method":"file_open_at","path":"/w","commit":"c1","file":"a.rs"}"#);
    let pages = WorkerRequest::FilePages(worker::FilePages {
        path: "/w".into(),
        commit: "c1".into(),
        file: "a.rs".into(),
        page_lines: 500,
        pages: vec![0, 2],
    });
    asked(pages, r#"{"method":"file_pages","path":"/w","commit":"c1","file":"a.rs","page_lines":500,"pages":[0,2]}"#);
    let range = WorkerRequest::FileReadRange(worker::FileReadRange {
        path: "/w".into(),
        file: "a.webm".into(),
        start: 8,
        length: 4,
    });
    asked(range, r#"{"method":"file_read_range","path":"/w","file":"a.webm","start":8,"length":4}"#);
}

#[test]
fn every_request_about_an_agent_keeps_its_form() {
    let settings = Settings {
        model: Some(ModelName::named("opus")),
        mode: Some(ApprovalMode { unasked: Unasked::Everything, beyond: Beyond::Asks, sandbox: None, plan: false }),
        effort: Some(Effort::High),
        ..Settings::default()
    };
    let spec = AgentSpec {
        cli_source: protocol::model::CliSource::Managed,
        session_id: "s".into(),
        run: RunId::new(4),
        agent: AgentKind::Claude,
        cwd: "/w".into(),
        start: protocol::capability::conversation::Start::Resume { conversation: "a".into() },
        settings,
        env: vec![],
        tools_token: Some(ToolsToken::new("t")),
        chat_questions: false,
        login: None,
        repository: None,
        interaction: protocol::model::InteractionMode::Typing,
        browser: false,
        computer: false,
        codex_apps: false,
    };
    asked(
        WorkerRequest::AgentStart(spec.clone()),
        r#"{"method":"agent_start","session_id":"s","run":4,"agent":"claude","cwd":"/w","start":"resume","conversation":"a","settings":{"model":"opus","mode":{"unasked":"everything","beyond":"asks"},"effort":"high","speed":null,"thinking":null,"persona":null,"style":null,"verbosity":null,"advisor":null,"budget":null},"env":[],"tools_token":"t"}"#,
    );
    asked(
        WorkerRequest::AgentStart(AgentSpec { browser: true, computer: true, codex_apps: true, ..spec.clone() }),
        r#"{"method":"agent_start","session_id":"s","run":4,"agent":"claude","cwd":"/w","start":"resume","conversation":"a","settings":{"model":"opus","mode":{"unasked":"everything","beyond":"asks"},"effort":"high","speed":null,"thinking":null,"persona":null,"style":null,"verbosity":null,"advisor":null,"budget":null},"env":[],"tools_token":"t","browser":true,"computer":true,"codex_apps":true}"#,
    );
    let in_a_repository_on_github =
        AgentSpec { repository: Some(GithubRepositoryName::named("cli/cli")), tools_token: None, ..spec.clone() };
    asked(
        WorkerRequest::AgentStart(in_a_repository_on_github),
        r#"{"method":"agent_start","session_id":"s","run":4,"agent":"claude","cwd":"/w","start":"resume","conversation":"a","settings":{"model":"opus","mode":{"unasked":"everything","beyond":"asks"},"effort":"high","speed":null,"thinking":null,"persona":null,"style":null,"verbosity":null,"advisor":null,"budget":null},"env":[],"repository":"cli/cli"}"#,
    );
    let under_a_login = AgentSpec {
        start: protocol::capability::conversation::Start::New { conversation: None },
        settings: Settings { model: Some(ModelName::named("opus")), ..Settings::default() },
        tools_token: None,
        chat_questions: false,
        login: Some(login()),
        ..spec
    };
    asked(
        WorkerRequest::AgentStart(under_a_login),
        r#"{"method":"agent_start","session_id":"s","run":4,"agent":"claude","cwd":"/w","start":"new","settings":{"model":"opus","mode":null,"effort":null,"speed":null,"thinking":null,"persona":null,"style":null,"verbosity":null,"advisor":null,"budget":null},"env":[],"login":{"token":"made-up"}}"#,
    );
    asked(
        WorkerRequest::AgentStop(worker::AgentStop { session_id: "s".into() }),
        r#"{"method":"agent_stop","session_id":"s"}"#,
    );
}

#[test]
fn every_request_of_an_agents_cli_outside_any_session_keeps_its_form() {
    let shot = Attachment { id: "a1".into(), name: "shot.png".into(), media_type: MediaType::Png, size_bytes: 4 };
    let images = vec![NewAttachment { attachment: shot, data: AttachmentBytes::new(b"\x89PNG".to_vec()) }];
    let title = worker::TitleFor {
        cli_source: protocol::model::CliSource::Managed,
        agent: AgentKind::Claude,
        prompt: "Fix this".into(),
        images,
        login: None,
    };
    let under_a_login = worker::TitleFor { images: vec![], login: Some(login()), ..title.clone() };
    // As it was before images and logins.
    let words_alone = worker::TitleFor { images: vec![], ..title.clone() };
    asked(WorkerRequest::TitleFor(words_alone), r#"{"method":"title_for","agent":"claude","prompt":"Fix this"}"#);
    asked(
        WorkerRequest::TitleFor(under_a_login),
        r#"{"method":"title_for","agent":"claude","prompt":"Fix this","login":{"token":"made-up"}}"#,
    );
    let title = WorkerRequest::TitleFor(title);
    asked(
        title,
        r#"{"method":"title_for","agent":"claude","prompt":"Fix this","images":[{"attachment":{"id":"a1","name":"shot.png","media_type":"image/png","size_bytes":4},"data":"iVBORw=="}]}"#,
    );
    asked(
        WorkerRequest::AccountFor(worker::AccountFor {
            cli_source: protocol::model::CliSource::Managed,
            agent: AgentKind::Claude,
            login: None,
        }),
        r#"{"method":"account_for","agent":"claude"}"#,
    );
    asked(
        WorkerRequest::AccountFor(worker::AccountFor {
            cli_source: protocol::model::CliSource::Managed,
            agent: AgentKind::Claude,
            login: Some(login()),
        }),
        r#"{"method":"account_for","agent":"claude","login":{"token":"made-up"}}"#,
    );
}

#[test]
fn a_request_with_no_fields_reads_with_fields_it_doesnt_know() {
    let read = |form: &str| frame::decode::<WorkerRequest>(form.as_bytes()).unwrap();

    assert_eq!(read(r#"{"method":"stop","newer":1}"#), WorkerRequest::Stop);
    assert_eq!(read(r#"{"method":"running_agents","newer":1}"#), WorkerRequest::RunningAgents);
    assert_eq!(read(r#"{"method":"cancel_setup","newer":1}"#), WorkerRequest::CancelSetup);
}
