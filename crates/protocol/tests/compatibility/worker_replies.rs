//! Spelled out, as a worker's requests are in `worker_calls.rs`, since a hub can be of another build than the worker
//! answering it.

use protocol::attachment::AttachmentBytes;
use protocol::capability::{Capabilities, Claimed};
use protocol::model::{
    AgentAccount, Branches, FileContents, FileOpened, FilePage, FilePages, FileRange, GitDiff, GitStatus, Head,
    PageLine, RunId, WorktreeFile, WorktreeFiles,
};
use protocol::worker::{self, RunningAgent, WorkerResponse};

use super::worker_calls::answered;

fn steers() -> Box<Capabilities> {
    let mut claims = Capabilities::default();
    claims.prompts.steer = Some(Claimed {});
    Box::new(claims)
}

#[test]
fn every_reply_about_the_connection_keeps_its_form() {
    let hello = WorkerResponse::Hello(worker::HelloReply {
        durable_retries_v1: false,
        streams: false,
        protocol_version: 4,
        build: Some("0.1.9".into()),
        reports_what_it_holds: false,
        takes_history: Vec::new(),
    });
    answered(hello, r#"{"result":"hello","protocol_version":4,"build":"0.1.9"}"#);
    let running = vec![RunningAgent {
        session_id: "s".into(),
        run: RunId::new(4),
        capabilities: steers(),
        unread: None,
        approvals: None,
    }];
    answered(
        WorkerResponse::RunningAgents(worker::RunningAgentsReply { agents: running }),
        r#"{"result":"running_agents","agents":[{"session_id":"s","run":4,"capabilities":{"conversation":{},"prompts":{"steer":{}},"output":{},"calls":{},"approvals":{},"asking":{},"settings":{},"turns":{},"context":{},"account":{},"background":{},"setup":{}}}]}"#,
    );
    answered(WorkerResponse::Ok, r#"{"result":"ok"}"#);
}

#[test]
fn every_reply_about_the_workspace_keeps_its_form() {
    let names = WorkerResponse::NamesGitHas(worker::NamesGitHasReply { names: vec!["aspen".into(), "main".into()] });
    answered(names, r#"{"result":"names_git_has","names":["aspen","main"]}"#);
    let ready = WorkerResponse::WorkspaceReady(worker::WorkspaceReady {
        path: "/w".into(),
        branch: "aspen".into(),
        base_ref: "origin/main".into(),
        warnings: vec!["no .env to copy".into()],
        branches: Some(Branches { head: Head::Branch { name: "aspen".into() }, had: vec![] }),
    });
    answered(
        ready,
        r#"{"result":"workspace_ready","path":"/w","branch":"aspen","base_ref":"origin/main","warnings":["no .env to copy"],"branches":{"head":{"kind":"branch","name":"aspen"},"had":[]}}"#,
    );
    answered(
        WorkerResponse::ArchivedGit(worker::ArchivedGit {
            branches: vec![worker::ArchivedBranch { name: "aspen".into(), commit: "abc123".into() }],
            bundle: Some(worker::ArchivedBundle::from(b"\0\0\0".as_slice())),
            bundle_omitted: false,
        }),
        r#"{"result":"archived_git","branches":[{"name":"aspen","commit":"abc123"}],"bundle":"AAAA"}"#,
    );
    answered(
        WorkerResponse::ArchivedGit(worker::ArchivedGit {
            branches: vec![worker::ArchivedBranch { name: "aspen".into(), commit: "abc123".into() }],
            bundle: None,
            bundle_omitted: true,
        }),
        r#"{"result":"archived_git","branches":[{"name":"aspen","commit":"abc123"}],"bundle_omitted":true}"#,
    );
    answered(WorkerResponse::SetupDone(worker::SetupDone { code: Some(0) }), r#"{"result":"setup_done","code":0}"#);
    answered(WorkerResponse::SetupDone(worker::SetupDone { code: None }), r#"{"result":"setup_done","code":null}"#);
    let log = WorkerResponse::SetupLog(worker::SetupLogReply { text: "Running the setup script\n".into() });
    answered(log, r#"{"result":"setup_log","text":"Running the setup script\n"}"#);
    let prepared = worker::BaseImagePrepared {
        warnings: vec![],
        code: Some(0),
        base_ref: "origin/main".into(),
        commit: "abc123".into(),
    };
    answered(
        WorkerResponse::BaseImagePrepared(prepared),
        r#"{"result":"base_image_prepared","code":0,"base_ref":"origin/main","commit":"abc123"}"#,
    );
    answered(
        WorkerResponse::ToolsServing(worker::ToolsServing { port: 50_123 }),
        r#"{"result":"tools_serving","port":50123}"#,
    );
}

#[test]
fn every_reply_about_the_worktree_keeps_its_form() {
    let status = GitStatus { branch: Some("birch".into()), head: Some("c1".into()), ..GitStatus::default() };
    answered(
        WorkerResponse::GitStatus(status),
        r#"{"result":"git_status","branch":"birch","head":"c1","ahead":0,"behind":0,"files":[],"unreferenced_commits":false}"#,
    );
    let no_commit_yet = GitStatus { branch: Some("birch".into()), ..GitStatus::default() };
    answered(
        WorkerResponse::GitStatus(no_commit_yet),
        r#"{"result":"git_status","branch":"birch","head":null,"ahead":0,"behind":0,"files":[],"unreferenced_commits":false}"#,
    );
    let diff = GitDiff { base_commit: "c1".into(), patch: String::new(), truncated: false };
    answered(WorkerResponse::GitDiff(diff), r#"{"result":"git_diff","base_commit":"c1","patch":"","truncated":false}"#);
    let written = WorkerResponse::AttachmentWritten(worker::AttachmentWritten {
        path: "/w/.context/attachments/build.log".into(),
    });
    answered(written, r#"{"result":"attachment_written","path":"/w/.context/attachments/build.log"}"#);
    let files = WorktreeFiles { paths: vec!["a.rs".into()], folders: vec!["target".into()], truncated: false };
    answered(
        WorkerResponse::Files(files),
        r#"{"result":"files","paths":["a.rs"],"folders":["target"],"truncated":false}"#,
    );
    let text = FileContents::Text { text: "one".into(), version: None };
    answered(
        WorkerResponse::FileContents(text.clone().into()),
        r#"{"result":"file_contents","kind":"text","text":"one"}"#,
    );
    let ignored = WorktreeFile { contents: text, ignored: true };
    answered(
        WorkerResponse::FileContents(ignored),
        r#"{"result":"file_contents","kind":"text","text":"one","ignored":true}"#,
    );
    answered(WorkerResponse::FileOpened(FileOpened::NotText), r#"{"result":"file_opened","kind":"not_text"}"#);
    let line = PageLine { text: "fn main() {}".into(), cut: None };
    let pages = FilePages { pages: vec![FilePage { index: 0, lines: vec![line] }] };
    answered(
        WorkerResponse::FilePages(pages),
        r#"{"result":"file_pages","pages":[{"index":0,"lines":[{"text":"fn main() {}"}]}]}"#,
    );
    let range = FileRange { start: 8, data: AttachmentBytes::new(b"webm".to_vec()), file_bytes: 12 };
    answered(
        WorkerResponse::FileRange(range),
        r#"{"result":"file_range","start":8,"data":"d2VibQ==","file_bytes":12}"#,
    );
}

#[test]
fn every_reply_about_an_agent_keeps_its_form() {
    let started =
        worker::AgentStarted { pid: 4242, run: RunId::new(4), already_running: false, capabilities: steers() };
    answered(
        WorkerResponse::AgentStarted(started),
        r#"{"result":"agent_started","pid":4242,"run":4,"already_running":false,"capabilities":{"conversation":{},"prompts":{"steer":{}},"output":{},"calls":{},"approvals":{},"asking":{},"settings":{},"turns":{},"context":{},"account":{},"background":{},"setup":{}}}"#,
    );
    answered(WorkerResponse::AgentNotRunning, r#"{"result":"agent_not_running"}"#);
    answered(
        WorkerResponse::Title(worker::TitleReply { title: "Fix the login bug".into() }),
        r#"{"result":"title","title":"Fix the login bug"}"#,
    );
    let account = AgentAccount {
        id: Some("acc".into()),
        logged_in: true,
        model_provider: Some("Anthropic API".into()),
        plan: Some("Max".into()),
        login: Some("Claude account".into()),
        email: Some("person@example.com".into()),
    };
    answered(
        WorkerResponse::Account(account),
        r#"{"result":"account","id":"acc","logged_in":true,"model_provider":"Anthropic API","plan":"Max","login":"Claude account","email":"person@example.com"}"#,
    );
}
