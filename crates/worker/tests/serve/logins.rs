use std::path::{Path, PathBuf};

use protocol::client::ErrorCode;
use protocol::frame;
use protocol::model::{AgentKind, AgentLogin, LoginToken};
use protocol::worker::{
    AccountFor, AgentSpec, ServeTools, TitleFor, ToolsToken, WorkerCall, WorkerOutcome, WorkerRequest, WorkerResponse,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::{Worker, agent_start, config, hello, reply, send, start_worker};

const PROGRAM: &str = env!("CARGO_BIN_FILE_LOGIN_STANDIN_login_standin");

fn cli(dir: &Path, mode: &str) -> PathBuf {
    let binary = dir.join(format!("login-cli{}", std::env::consts::EXE_SUFFIX));
    process::testing::install_program(Path::new(PROGRAM), &binary).unwrap();
    std::fs::write(dir.join("login-script.json"), serde_json::json!({"mode":mode}).to_string()).unwrap();
    binary
}

fn login(token: &str) -> AgentLogin {
    AgentLogin { token: LoginToken::new(token) }
}

async fn ran(dir: &Path, times: usize) -> Vec<String> {
    let ran = dir.join("ran");
    waiting::task::wait_ok(|| {
        let mut lines: Vec<String> =
            std::fs::read_to_string(&ran).unwrap_or_default().lines().map(str::to_string).collect();
        if lines.len() < times {
            return Err("the CLI to have run");
        }
        lines.sort();
        Ok(lines)
    })
    .await
}

#[tokio::test]
async fn stopping_the_worker_cancels_an_agent_still_initializing() {
    let dir = tempfile::tempdir().unwrap();
    let Worker { read, mut write, running } = start_worker(config(dir.path(), Some(cli(dir.path(), "hold-start"))));
    let mut frames = BufReader::new(read).lines();
    send(&mut write, [hello(), WorkerRequest::ServeTools(ServeTools { port: None })]).await;
    assert!(matches!(reply(&mut frames, 1).await, WorkerOutcome::Response(WorkerResponse::ToolsServing(_))));
    let start = AgentSpec { chat_questions: true, ..agent_start("s", dir.path(), Some(ToolsToken::new("token-s"))) };
    send(&mut write, [WorkerRequest::AgentStart(start)]).await;
    let ready = dir.path().join("guard-ready");
    let pid = waiting::task::wait_ok(|| {
        std::fs::read_to_string(&ready).ok().and_then(|s| s.parse().ok()).ok_or("the CLI to receive initialize")
    })
    .await;

    // With the CLI blocked, advancing to its initialization deadline would also end the start.
    tokio::time::pause();
    let stopped = tokio::time::Instant::now();
    write.shutdown().await.unwrap();
    let outcome = reply(&mut frames, 0).await;
    assert!(stopped.elapsed().is_zero(), "the worker waited for initialization to time out");
    tokio::time::resume();

    let WorkerOutcome::Error(error) = outcome else { panic!("{outcome:?}") };
    assert_eq!(error.code, ErrorCode::Worker);
    waiting::task::for_signal("the worker to exit", running).await.unwrap();
    waiting::task::wait("the CLI to exit", || !process::testing::is_running(pid)).await;
}

/// What a launch sets in the agent's environment can't put another token in its place, or an API key before it.
#[tokio::test]
async fn an_agent_a_title_and_an_account_read_each_run_under_the_login_they_came_with() {
    let dir = tempfile::tempdir().unwrap();
    let Worker { read: hub_read, write: mut hub_write, running } =
        start_worker(config(dir.path(), Some(cli(dir.path(), "record-login"))));
    let mut frames = BufReader::new(hub_read).lines();
    let env = [("CLAUDE_CODE_OAUTH_TOKEN", "from-the-env"), ("ANTHROPIC_API_KEY", "from-the-env")];
    let env = env.map(|(name, value)| (name.to_string(), value.to_string())).to_vec();
    let start = AgentSpec { env, login: Some(login("for-the-agent")), ..agent_start("s", dir.path(), None) };
    let account = AccountFor {
        cli_source: protocol::model::CliSource::Managed,
        agent: AgentKind::Claude,
        login: Some(login("for-the-account")),
    };
    let title = TitleFor {
        cli_source: protocol::model::CliSource::Managed,
        agent: AgentKind::Claude,
        prompt: "Fix it".into(),
        images: vec![],
        login: Some(login("for-the-title")),
    };
    let calls =
        [hello(), WorkerRequest::AgentStart(start), WorkerRequest::AccountFor(account), WorkerRequest::TitleFor(title)];

    let mut answered = Vec::new();
    for (id, request) in calls.into_iter().enumerate() {
        let id = id as u64;
        hub_write.write_all(&frame::encode(&WorkerCall { id, request }).unwrap()).await.unwrap();
        answered.push(reply(&mut frames, id).await);
    }

    assert_eq!(
        ran(dir.path(), 3).await,
        ["account for-the-account none", "agent for-the-agent none", "title for-the-title none"],
        "{answered:?}"
    );
    assert!(matches!(answered[1], WorkerOutcome::Response(WorkerResponse::AgentStarted(_))), "{answered:?}");
    assert!(matches!(answered[3], WorkerOutcome::Response(WorkerResponse::Title(_))), "{answered:?}");
    let WorkerOutcome::Response(WorkerResponse::Account(account)) = &answered[2] else { panic!("{answered:?}") };
    assert_eq!((account.logged_in, account.login.as_deref(), &account.id), (true, Some("Long-lived token"), &None));
    hub_write.shutdown().await.unwrap();
    waiting::task::for_signal("the worker to exit", running).await.unwrap();
}

#[tokio::test]
async fn without_a_login_the_cli_is_given_no_token_even_after_a_call_that_had_one() {
    let dir = tempfile::tempdir().unwrap();
    let Worker { read: hub_read, write: mut hub_write, running } =
        start_worker(config(dir.path(), Some(cli(dir.path(), "record-login"))));
    let mut frames = BufReader::new(hub_read).lines();
    let under_a_login = AccountFor {
        cli_source: protocol::model::CliSource::Managed,
        agent: AgentKind::Claude,
        login: Some(login("for-the-first")),
    };
    let without = AccountFor { cli_source: protocol::model::CliSource::Managed, agent: AgentKind::Claude, login: None };
    let calls = [hello(), WorkerRequest::AccountFor(under_a_login), WorkerRequest::AccountFor(without)];

    for (id, request) in calls.into_iter().enumerate() {
        let id = id as u64;
        hub_write.write_all(&frame::encode(&WorkerCall { id, request }).unwrap()).await.unwrap();
        reply(&mut frames, id).await;
    }

    // What the machine's environment holds, as `config` gives it.
    let machine = process::testing::git_environment();
    let own = |name: &str| machine.get(name).map_or("none".to_string(), |value| value.to_string_lossy().into_owned());
    let without = format!("account {} {}", own("CLAUDE_CODE_OAUTH_TOKEN"), own("ANTHROPIC_API_KEY"));
    assert_eq!(ran(dir.path(), 2).await, ["account for-the-first none".to_string(), without]);
    hub_write.shutdown().await.unwrap();
    waiting::task::for_signal("the worker to exit", running).await.unwrap();
}
