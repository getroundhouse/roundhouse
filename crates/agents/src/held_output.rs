#![cfg(test)]
//! A CLI that exits while something it started holds its stdout and stderr open.

use std::time::Duration;

use protocol::event::EventBody;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::{AgentOptions, AgentOutput, DrainGrace};

const GRACE: Duration = Duration::from_secs(7);
const LINES: usize = 40;
const HELD: &str = "held";

pub(crate) struct HeldOutput {
    gone: watch::Sender<bool>,
}

impl HeldOutput {
    pub(crate) fn new() -> Self {
        Self { gone: watch::Sender::default() }
    }

    pub(crate) fn options(&self) -> AgentOptions {
        AgentOptions { gone: self.gone.clone(), drain_grace: DrainGrace(GRACE), ..AgentOptions::default() }
    }

    /// What the CLI does when it's asked for a conversation.
    pub(crate) fn rules(asked_with: &str) -> Value {
        let mut actions: Vec<_> = (0..LINES).map(|n| json!({"method":"test/said","params":{"n":n}})).collect();
        actions.extend([json!(format!("outlived-while {HELD}")), json!("exit")]);
        json!([{"on":asked_with,"actions":actions}])
    }

    /// Nobody reads the output, which has room for one thing, until the pipes have been given up on. What was read
    /// from them by then still comes, in order and before the exit.
    pub(crate) async fn given_up_on_once(self, room: &std::path::Path, output: &mut mpsc::Receiver<AgentOutput>) {
        std::fs::write(room.join(HELD), "").unwrap();
        let mut said = Vec::new();
        while said.is_empty() {
            said.extend(line(&waiting::task::for_signal("the CLI's first line", output.recv()).await.unwrap()));
        }
        let mut gone = self.gone.subscribe();
        waiting::task::for_signal("the CLI to exit", gone.wait_for(|gone| *gone)).await.unwrap();
        tokio::time::pause();
        let began = Instant::now();
        // The paused clock moves on only once there's nothing left to read.
        let unread = tokio::time::timeout(GRACE + Duration::from_secs(1), std::future::pending::<()>()).await;
        assert!(unread.is_err());

        loop {
            let next = waiting::task::for_signal("the exit", output.recv()).await.unwrap();
            if matches!(next, AgentOutput::Exited { .. }) {
                break;
            }
            said.extend(line(&next));
        }

        assert_eq!(said, (0..LINES).collect::<Vec<_>>());
        assert!(began.elapsed() < GRACE * 2, "each pipe had its own limit: {:?}", began.elapsed());
        assert!(room.join(HELD).exists(), "the pipes were open throughout");
    }
}

fn line(said: &AgentOutput) -> Option<usize> {
    let AgentOutput::Event { body: EventBody::AgentOther { kind, .. }, raw: Some(raw), .. } = said else { return None };
    let raw: Value = serde_json::from_str(raw).unwrap();
    (kind == "test/said").then(|| usize::try_from(raw["params"]["n"].as_u64().unwrap()).unwrap())
}
