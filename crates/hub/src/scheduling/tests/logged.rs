use telemetry_sdk::testing::Logs;
use tracing::{Instrument, warn};

use super::bench::Bench;

/// Even for a chat opened in a request, what its task logs names the chat and its workspace, and nothing of that
/// request.
#[tokio::test]
async fn what_a_chats_task_logs_says_whose_it_is() {
    // A span no log has is never there, so this has to come before the chat's.
    let _request = Logs::capture();
    let bench = Bench::new().instrument(crate::spans::request(1, 2)).await;

    let logged = bench.chat.change(|_, _| {
        // Only this thread's.
        let logs = Logs::capture();
        warn!(name: "a.chat", "In the chat's task");
        Ok(logs.events().remove(0)["context"].clone())
    });

    assert_eq!(logged.await.unwrap(), serde_json::json!({ "workspace_id": "w", "session_id": "s" }));
}
