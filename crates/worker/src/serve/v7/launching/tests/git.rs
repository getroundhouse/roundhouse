//! Which git settings, and which repository, what the worker starts is given.

use std::path::{Path, PathBuf};

use agents_managed::AgentClis;
use protocol::model::GithubToken;
use protocol::terminal::{TerminalSize, Typed};
use protocol::worker::link_settings::LinkSettingsClient;
use protocol::worker::terminals::{TerminalStart, TerminalTyped, TerminalsClient};
use protocol::worker::{GitCredential, GitCredentialSet, GithubCredential};

use super::super::super::running::{Hub, Starting};
use super::support::{cli, end, inputs, launch, stop};

fn ada() -> GithubCredential {
    let token = GithubToken::new("made-up");
    GithubCredential::Account(GitCredential { username: "ada".into(), token, identity: None })
}

async fn set(hub: &Hub, credential: GithubCredential) {
    LinkSettingsClient::new(hub.client()).set_git_credential(GitCredentialSet { credential }).await.unwrap().unwrap();
}

/// Waits for the CLI or terminal to finish writing line `times`.
async fn started(room: &Path, times: usize) -> String {
    let ran = room.join("ran");
    waiting::task::wait_ok(|| {
        let ran = std::fs::read_to_string(&ran).unwrap_or_default();
        let lines: Vec<_> = ran.lines().collect();
        if lines.len() == times && ran.ends_with('\n') {
            Ok(lines[times - 1].to_owned())
        } else {
            Err(format!("line {times} of the environment report: {ran}"))
        }
    })
    .await
}

/// `says` is what the CLI prints of how it was started.
fn starting(says: &str) -> Starting {
    let mut starting = Starting::new();
    let ran = starting.room.path().join("ran").display().to_string();
    let claude = cli(starting.room.path(), &format!("{says} >> '{ran}'"));
    starting.config.clis = AgentClis::new(None, Some(claude), None, None);
    starting
}

#[tokio::test]
async fn an_agent_and_a_terminal_use_the_hubs_git_credential_and_keep_the_machines_temporary_folder() {
    let report = r#"printf '%s\n' "$(git config --get include.path || echo none) $TMPDIR""#;
    let mut starting = starting(report);
    starting.config.pty_starter = env!("CARGO_BIN_FILE_SESSION_STARTER_session_starter").into();
    let mut machine = process::testing::git_environment();
    let room = starting.room.path().to_owned();
    starting.config.machine = machine.set("SHELL", "/bin/sh").set("HOME", &room).set("TMPDIR", &room).given();
    let running = starting.run().await;
    let hub = running.dialed().await;
    let worktree = repository(&room.join("project"));
    hub.tools().await;
    set(&hub, ada()).await;
    let expected = format!("{} {}", room.join("state/git-credential/config").display(), room.display());
    launch(&hub, inputs(&worktree), 1).await;
    assert_eq!(started(&room, 1).await, expected);
    assert!(worktree.join(".context/.gitignore").is_file());
    assert!(!worktree.join(".context/tmp").is_symlink());

    let terminals = TerminalsClient::new(hub.client());
    let start = TerminalStart {
        terminal: "t".into(),
        size: TerminalSize { cols: 80, rows: 24 },
        cwd: worktree.to_str().unwrap().to_owned(),
        env: Vec::new(),
        opened_at_ms: 0,
    };

    terminals.start(start).await.unwrap().unwrap();
    let text = format!("{report} >> '{}'\r", room.join("ran").display());
    terminals.typed(TerminalTyped { terminal: "t".into(), typed: Typed::Text { text } }).await.unwrap().unwrap();

    assert_eq!(started(&room, 2).await, expected);

    set(&hub, GithubCredential::MachineLogin).await;
    end(&hub, 1).await;
    launch(&hub, inputs(&worktree), 2).await;
    assert_eq!(started(&room, 3).await, format!("none {}", room.display()));
    stop(running, &hub).await;
}

/// They're removed, so no snapshot of the machine keeps a token, and a worker that was killed leaves none for long.
#[tokio::test]
async fn a_worker_removes_stale_credentials_at_startup_and_current_credentials_at_shutdown() {
    let starting = Starting::new();
    let files = starting.room.path().join("state/git-credential");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::write(files.join("credential.json"), r#"{"kind":"account","username":"x","token":"x"}"#).unwrap();

    let running = starting.run().await;
    let hub = running.dialed().await;
    assert!(!files.exists(), "what the last worker left was still there once this one had dialed");
    set(&hub, ada()).await;
    assert!(files.join("credential.json").exists());

    let _room = stop(running, &hub).await;
    assert!(!files.exists(), "this worker's files were still there once it had ended");
}

/// Makes a repository in `dir` and returns its path with every link in it followed, as git names it.
fn repository(dir: &Path) -> PathBuf {
    process::testing::repository_with_a_commit(dir);
    dir.canonicalize().unwrap()
}

/// Its environment names another repository, as for a worker started from inside a git hook in another repository, or
/// from a shell with `GIT_DIR` exported.
#[tokio::test]
async fn an_agent_works_in_its_worktrees_repository_whichever_the_workers_environment_names() {
    let mut starting = starting(r#"printf '%s %s\n' "$(git rev-parse --show-toplevel)" "${GIT_DIR:-none}""#);
    let room = starting.room.path().to_owned();
    let (own, other) = (repository(&room.join("own")), repository(&room.join("other")));
    let mut machine = process::testing::git_environment();
    machine
        .set("GIT_DIR", other.join(".git"))
        .set("GIT_WORK_TREE", &other)
        .set("GIT_INDEX_FILE", other.join(".git").join("index"));
    starting.config.machine = machine.given();
    let running = starting.run().await;
    let hub = running.dialed().await;
    hub.tools().await;

    launch(&hub, inputs(&own), 1).await;
    assert_eq!(started(&room, 1).await, format!("{} none", own.display()));
    stop(running, &hub).await;
}
