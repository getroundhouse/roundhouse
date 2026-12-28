#![cfg(test)]
//! A CLI that exits while something it started holds its stdout and stderr open.

use std::time::Duration;

use agents::claude::spawn_at;
use agents::{AgentOptions, AgentOutput, DrainGrace};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use super::process::{script, spec, until_exit};

const GRACE: Duration = Duration::from_secs(7);

#[tokio::test]
async fn pipes_held_open_share_one_limit_and_whats_read_is_said_before_the_exit() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("held"), "").unwrap();
    let cli = script(
        dir.path(),
        r#"printf '{"type":"system","subtype":"init","session_id":"s"}\n'
printf '{"type":"test_said"}\n'
while [ -e held ]; do sleep 0.05; done &
exit 3"#,
    );
    let (tx, mut rx) = mpsc::channel(64);
    let gone = watch::Sender::new(false);
    let mut exited = gone.subscribe();
    let options = AgentOptions { gone, drain_grace: DrainGrace(GRACE), ..AgentOptions::default() };
    let _agent = spawn_at(cli, spec(dir.path()), tx, options).await.unwrap();
    waiting::task::for_signal("the CLI to exit", exited.wait_for(|gone| *gone)).await.unwrap();

    tokio::time::pause();
    let began = Instant::now();
    let said = until_exit(&mut rx).await;

    let kinds = said
        .iter()
        .filter(|said| matches!(said, AgentOutput::Event { raw: Some(raw), .. } if raw.contains("test_said")));
    assert_eq!(kinds.count(), 1, "{said:?}");
    assert!(matches!(said.last(), Some(AgentOutput::Exited { code: Some(3), requested: false, .. })), "{said:?}");
    // The exit is said only once the pipes have had their limit, and that's the same one.
    assert!(began.elapsed() > GRACE / 2 && began.elapsed() < GRACE * 2, "{:?}", began.elapsed());
    assert!(dir.path().join("held").exists(), "the pipes were open throughout");
}
