#![cfg(test)]
use std::pin::pin;

use serde_json::json;

use super::harness::Harness;
use crate::antigravity::swap::ensure_mode_process;
use crate::testing::waits;
use crate::{AgentError, AgentOptions, AgentOutput, AgentProcess as _};

#[tokio::test]
async fn a_process_that_isnt_seen_to_exit_isnt_replaced() {
    for (seen, launches) in [(false, 1), (true, 2)] {
        let mut h = Harness::with_options(&json!([]), AgentOptions::default());
        let agent = h.started().await;
        let first = agent.pid();
        agent.shared.state.lock().mode = super::super::claims::plan();

        let mut replacing = pin!(ensure_mode_process(&agent.shared));
        // It's been told to exit once this has first been polled.
        assert!(waits(&mut replacing).await);
        if !seen {
            process::testing::reap(first);
        }
        let replaced = waiting::task::for_signal("the change of mode", replacing).await;

        let calls = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
        assert_eq!(calls.matches("launch_args").count(), launches);
        if seen {
            replaced.unwrap();
            agent.stop().await;
            continue;
        }
        assert!(matches!(replaced, Err(AgentError::Failed(_))), "{replaced:?}");
        while let Some(said) = waiting::task::for_signal("the output to end", h.rx.recv()).await {
            assert!(!matches!(said, AgentOutput::Exited { .. }));
        }
        assert!(agent.is_gone());
        assert!(!waiting::task::for_signal("Stop to answer", agent.stop()).await);
    }
}
