use std::path::{Path, PathBuf};

use agents_managed::AgentClis;
use protocol::model::{AgentLogin, LoginToken};
use protocol::worker::archiving::{ArchiveStep, ArchivingClient};
use protocol::worker::executions::{PromptFailure, WorkerEvent};
use protocol::worker::preparation::LaunchInputs;

use super::super::super::running::{Hub, Running, Starting};
use super::super::super::worker_ending::Recorded;
use super::support::{inputs, launch, stop};

const PROGRAM: &str = env!("CARGO_BIN_FILE_LOGIN_STANDIN_login_standin");
const STOPPING: &str = "the worker is stopping";

fn starting(mode: &str) -> Starting {
    let mut starting = Starting::new();
    let cli = starting.room.path().join(format!("login-cli{}", std::env::consts::EXE_SUFFIX));
    process::testing::install_program(Path::new(PROGRAM), &cli).unwrap();
    starting.config.clis = AgentClis::new(None, Some(cli), None, None);
    let script = serde_json::json!({"mode":mode}).to_string();
    std::fs::write(starting.room.path().join("login-script.json"), script).unwrap();
    starting
}

fn in_room(running: &Running, file: &str) -> PathBuf {
    running.room.path().join(file)
}

/// A worker whose agent's CLI never finishes initializing, and that CLI's PID.
async fn initializing() -> (Running, Hub, u32) {
    let running = starting("hold-start").run().await;
    let (hub, worktree) = (running.dialed().await, running.worktree());
    hub.tools().await;
    launch(&hub, inputs(&worktree), 1).await;
    let ready = in_room(&running, "guard-ready");
    let pid = waiting::task::wait_ok(|| {
        std::fs::read_to_string(&ready).ok().and_then(|s| s.parse().ok()).ok_or("the CLI to receive initialize")
    })
    .await;
    (running, hub, pid)
}

/// Why the agent didn't start.
async fn launch_failure(recorded: &Recorded) -> String {
    waiting::task::wait_ok(|| {
        let events = recorded.0.lock();
        let failure = events.iter().find_map(|event| {
            let WorkerEvent::PromptFailed { failure: PromptFailure::Launch(cause), .. } = &event.value else {
                return None;
            };
            Some(cause.clone())
        });
        failure.ok_or("the launch to fail")
    })
    .await
}

#[tokio::test]
async fn stopping_the_worker_cancels_an_agent_still_initializing() {
    let (running, hub, pid) = initializing().await;
    let recorded = Recorded::default();
    let _watch = recorded.follow(&hub.link, u64::MAX).await;

    hub.stops_the_worker().await;

    assert_eq!(launch_failure(&recorded).await, STOPPING, "it waited for the CLI to give up");
    running.finished().await;
    waiting::task::wait("the CLI to exit", || !process::testing::is_running(pid)).await;
}

/// It has to see the agent exit, which it can't once it has let go of the start.
#[tokio::test]
async fn an_archive_waits_for_an_agent_still_initializing() {
    let (running, hub, pid) = initializing().await;
    let recorded = Recorded::default();
    let _watch = recorded.follow(&hub.link, u64::MAX).await;

    ArchivingClient::new(hub.client()).prepare(7, ArchiveStep::Drain).await.unwrap();
    process::signal_group(pid, process::Signal::Kill);

    let cause = launch_failure(&recorded).await;
    assert_ne!(cause, STOPPING, "it let go of an agent it hadn't seen exit");
    stop(running, &hub).await;
}

/// What a launch sets in the agent's environment can't put another token in its place, or an API key before it.
#[tokio::test]
async fn an_agent_runs_under_the_login_it_came_with() {
    let running = starting("record-login").run().await;
    let (hub, worktree) = (running.dialed().await, running.worktree());
    hub.tools().await;
    let env = [("CLAUDE_CODE_OAUTH_TOKEN", "from-the-env"), ("ANTHROPIC_API_KEY", "from-the-env")];
    let env = env.map(|(name, value)| (name.to_string(), value.to_string())).to_vec();
    let login = Some(AgentLogin { token: LoginToken::new("for-the-agent") });

    launch(&hub, LaunchInputs { env, login, ..inputs(&worktree) }, 1).await;

    let ran = in_room(&running, "ran");
    let ran = waiting::task::wait_ok(|| {
        let ran = std::fs::read_to_string(&ran).unwrap_or_default();
        if ran.ends_with('\n') { Ok(ran) } else { Err("the CLI to have run") }
    })
    .await;
    assert_eq!(ran, "agent for-the-agent none\n");
    stop(running, &hub).await;
}
