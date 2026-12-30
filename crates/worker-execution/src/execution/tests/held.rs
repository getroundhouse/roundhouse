#![cfg(test)]
use agents::AgentOutput;
use protocol::fixtures::events::text;

use super::cancelling::SlowChat;
use crate::execution::NotAdmitted;

#[tokio::test(start_paused = true)]
async fn a_launch_waits_for_a_release_while_stop_is_admitted_and_output_still_arrives() {
    let mut slow = SlowChat::starting().await;
    slow.chat.until("starting, run 1 launching").await;
    slow.chat.hub.stop().unwrap();
    tokio::time::advance(std::time::Duration::from_hours(1)).await;

    for label in ["first", "second", "third"] {
        slow.output.send(AgentOutput::event(text(label, label), None)).await.unwrap();
    }
    assert_eq!(slow.chat.until("said third").await, ["said first", "said second", "said third"]);
    assert!(slow.chat.execution.lane().ending(None));
    assert_eq!(slow.chat.hub.deliver(slow.chat.delivery("b", 2)), Err(NotAdmitted::Busy));

    slow.exit(false).await;
    slow.starts.open();
    slow.chat.until("stopped").await;
    assert!(!slow.chat.execution.lane().ending(None));
}
