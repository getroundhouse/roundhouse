#![cfg(test)]
//! Claude's process ends without the adapter seeing it exit, since something else waited for it.

use std::path::Path;

use agents::claude::spawn_at;
use agents::{AgentOptions, AgentOutput, ExecutionReport};
use process::ProcessRecord;
use protocol::model::{AgentLogin, LoginToken};
use tokio::sync::mpsc;

use crate::process::{give, script, spec};

/// Says its first launch used the wrong flag, then waits. `then` is what the corrected launch does.
fn launched_wrong(then: &str) -> String {
    format!(
        r#"echo launched >> launches
case " $* " in *" --session-id s "*) echo "Error: Session ID s is already in use." >&2; : > ready; exec sleep 100;; esac
{then}"#
    )
}

fn launches(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("launches")).unwrap().lines().count()
}

/// Reaps the CLI recorded at `pid_file` once it has said what was wrong.
async fn reap_once_ready(dir: &Path, pid_file: &Path) {
    let ready = dir.join("ready");
    waiting::task::wait("the CLI to say it was launched wrong", || ready.exists()).await;
    process::testing::reap(ProcessRecord::read(pid_file).unwrap().pid);
}

#[tokio::test]
async fn a_cli_that_isnt_seen_to_exit_isnt_launched_again() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("pid");
    let (tx, mut rx) = mpsc::channel(16);
    let options = AgentOptions { pid_file: Some(pid_file.clone()), ..AgentOptions::default() };
    let cli = script(dir.path(), &launched_wrong("exec sleep 100"));
    let agent = spawn_at(cli, spec(dir.path()), tx, options).await.unwrap();
    give(&agent, "go");

    reap_once_ready(dir.path(), &pid_file).await;

    while let Some(said) = waiting::task::for_signal("the output to end", rx.recv()).await {
        let settles = matches!(said, AgentOutput::Execution(ExecutionReport::Handoff { .. }));
        assert!(!settles && !matches!(said, AgentOutput::Exited { .. }), "{said:?}");
    }
    assert_eq!(launches(dir.path()), 1);
    assert!(agent.is_gone());
    assert!(pid_file.exists(), "one that may still run keeps its record");
    assert!(!waiting::task::for_signal("Stop to answer", agent.stop()).await);
}

#[tokio::test]
async fn a_start_whose_cli_isnt_seen_to_exit_fails_without_another() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("pid");
    let options = AgentOptions {
        pid_file: Some(pid_file.clone()),
        login: Some(AgentLogin { token: LoginToken::new("synthetic") }),
        ..AgentOptions::default()
    };
    let cli = script(dir.path(), &launched_wrong("exit 1"));

    let starting = spawn_at(cli, spec(dir.path()), mpsc::channel(16).0, options);
    let (started, ()) = tokio::join!(starting, reap_once_ready(dir.path(), &pid_file));

    assert!(started.is_err());
    assert_eq!(launches(dir.path()), 1);
}
