//! What the adapter asks the CLI for after a turn, with no one waiting for the answer.

use agents::claude::spawn_at;
use agents::{Activity, AgentForeground, AgentOptions, AgentOutput, ExecutionReport};
use protocol::capability::Report;
use tokio::sync::mpsc;

use super::process::{give, script, spec};

/// Says something before each answer, so an output with room for one thing is full as the answer comes.
const ANSWERS_AFTER_A_TURN: &str = r#"answer() {
id=$(printf '%s' "$line" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
printf '{"type":"test_said"}\n'
printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":%s}}\n' "$id" "$1"
}
while read -r line; do case "$line" in
*'"type":"user"'*)
uuid=$(printf '%s' "$line" | sed 's/.*"uuid":"\([^"]*\)".*/\1/')
printf '{"type":"command_lifecycle","command_uuid":"%s","state":"started"}\n' "$uuid"
printf '{"type":"system","subtype":"init","session_id":"s"}\n'
printf '{"type":"result","subtype":"success","is_error":false,"result":"done"}\n';;
*get_context_usage*) answer '{"totalTokens":5,"maxTokens":10}'; : > answered;;
*get_usage*) answer '{}';;
esac; done"#;

#[tokio::test]
async fn how_full_the_context_is_after_a_turn_is_reported_even_if_nobody_was_reading() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = mpsc::channel(1);
    let cli = script(dir.path(), ANSWERS_AFTER_A_TURN);
    let agent = spawn_at(cli, spec(dir.path()), tx, AgentOptions::default()).await.unwrap();
    give(&agent, "go");
    let mut ran = false;
    loop {
        let said = waiting::task::for_signal("the turn to end", rx.recv()).await.unwrap();
        let AgentOutput::Execution(ExecutionReport::Foreground(AgentForeground { activity, .. })) = said else {
            continue;
        };
        ran |= activity != Activity::Idle;
        if ran && activity == Activity::Idle {
            break;
        }
    }

    waiting::task::wait("the CLI to answer", || dir.path().join("answered").exists()).await;

    loop {
        let said = waiting::task::for_signal("the context's report", rx.recv()).await.unwrap();
        if let AgentOutput::Report(Report::Context { context }) = said {
            assert_eq!((context.used_tokens, context.max_tokens), (5, 10));
            break;
        }
    }
    // The exit would wait for room too.
    drop(rx);
    agent.stop().await;
}
