use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader, DuplexStream};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::{Dialect, Rpc, refused};
use crate::AgentError;

fn pipe_rpc(dialect: Dialect) -> (BufReader<DuplexStream>, Rpc) {
    let (writer, reader) = tokio::io::duplex(4096);
    let rpc = Rpc::new(writer, dialect, "TestPeer", None);
    (BufReader::new(reader), rpc)
}

#[tokio::test]
async fn jsonrpc2_frames_include_version_and_route_numeric_and_string_ids() {
    let (mut out, rpc) = pipe_rpc(Dialect::JsonRpc2);

    let (id, rx) = rpc.send_request("session/prompt", json!({ "sessionId": "s" })).await.unwrap();
    assert_eq!(id, 1);
    let mut line = String::new();
    out.read_line(&mut line).await.unwrap();
    let sent: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(sent, json!({ "jsonrpc": "2.0", "id": 1, "method": "session/prompt", "params": { "sessionId": "s" } }));

    // Server-initiated requests carry `method` even if their ID overlaps client request 1.
    assert!(
        !rpc.answered(&json!({ "jsonrpc": "2.0", "id": "1", "method": "session/request_permission", "params": {} }))
    );

    assert!(rpc.answered(&json!({ "jsonrpc": "2.0", "id": "1", "result": { "stopReason": "end_turn" } })));
    assert_eq!(rx.await.unwrap().unwrap(), json!({ "stopReason": "end_turn" }));

    rpc.reply(json!("srv-7"), json!({ "outcome": "cancelled" })).await.unwrap();
    line.clear();
    out.read_line(&mut line).await.unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&line).unwrap(),
        json!({ "jsonrpc": "2.0", "id": "srv-7", "result": { "outcome": "cancelled" } })
    );

    rpc.refuse(json!("srv-8"), "not here").await.unwrap();
    line.clear();
    out.read_line(&mut line).await.unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&line).unwrap(),
        json!({ "jsonrpc": "2.0", "id": "srv-8", "error": { "code": -32601, "message": "not here" } })
    );

    rpc.close().await;
}

#[tokio::test]
async fn bare_dialect_omits_jsonrpc_member_and_classifies_errors() {
    let (mut out, rpc) = pipe_rpc(Dialect::Bare);

    let (_, rx_unknown) = rpc.send_request("missing", json!({})).await.unwrap();
    let (_, rx_internal) = rpc.send_request("boom", json!({})).await.unwrap();
    let (_, rx_refused) = rpc.send_request("denied", json!({})).await.unwrap();

    let mut line = String::new();
    out.read_line(&mut line).await.unwrap();
    assert!(serde_json::from_str::<Value>(&line).unwrap().get("jsonrpc").is_none());

    rpc.answered(&json!({ "id": 1, "error": { "code": -32601, "message": "unknown" } }));
    rpc.answered(&json!({ "id": 2, "error": { "code": -32603, "message": "internal" } }));
    rpc.answered(&json!({ "id": 3, "error": { "code": -32000, "message": "auth required" } }));

    let e1 = rx_unknown.await.unwrap().unwrap_err();
    let e2 = rx_internal.await.unwrap().unwrap_err();
    let e3 = rx_refused.await.unwrap().unwrap_err();
    assert!(matches!(e1, AgentError::UnknownRequest(_)) && refused(&e1));
    assert!(matches!(e2, AgentError::Failed(_)) && !refused(&e2));
    assert!(matches!(e3, AgentError::Refused(_)) && refused(&e3));

    rpc.refuse(json!(9), "not here").await.unwrap();
    let mut last = String::new();
    for _ in 0..3 {
        last.clear();
        out.read_line(&mut last).await.unwrap();
    }
    assert_eq!(
        serde_json::from_str::<Value>(&last).unwrap(),
        json!({ "id": 9, "error": { "code": -32601, "message": "not here" } })
    );

    rpc.close().await;
}

const LIMIT: Duration = Duration::from_secs(30);
const JUST_BEFORE: Duration = LIMIT.checked_sub(Duration::from_millis(1)).unwrap();

/// Its pipe holds less than any message, so one is sent only as it's taken.
fn narrow() -> (BufReader<DuplexStream>, Arc<Rpc>) {
    let (writer, reader) = tokio::io::duplex(4);
    (BufReader::new(reader), Arc::new(Rpc::new(writer, Dialect::Bare, "TestPeer", None)))
}

fn asking(rpc: &Arc<Rpc>, by: Instant) -> JoinHandle<super::RpcReply> {
    let rpc = Arc::clone(rpc);
    tokio::spawn(async move { rpc.ask_by(by, "take", json!({})).await })
}

async fn given(asking: JoinHandle<super::RpcReply>) -> super::RpcReply {
    waiting::task::for_signal("the request to be over", asking).await.unwrap()
}

async fn line(out: &mut BufReader<DuplexStream>) -> Value {
    let mut line = String::new();
    out.read_line(&mut line).await.unwrap();
    serde_json::from_str(&line).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_request_partly_taken_at_its_limit_is_given_up_and_nothing_is_sent_after_it() {
    let (mut out, rpc) = narrow();
    let by = Instant::now() + LIMIT;
    let asking = asking(&rpc, by);
    out.fill_buf().await.unwrap();
    tokio::time::advance(JUST_BEFORE).await;
    assert!(!asking.is_finished());

    let answer = given(asking).await;

    assert!(matches!(answer, Err(AgentError::NoAnswer)), "{answer:?}");
    assert_eq!(Instant::now(), by);
    let next = waiting::task::for_signal("another message to be refused", rpc.notify("next", json!({}))).await;
    assert!(matches!(next, Err(AgentError::Exited)), "{next:?}");
    let mut taken = String::new();
    waiting::task::for_signal("the input to be closed", out.read_to_string(&mut taken)).await.unwrap();
    assert_eq!(taken, r#"{"id":1,"#[..taken.len()], "only the start of the request");
}

#[tokio::test(start_paused = true)]
async fn one_limit_covers_a_request_and_its_answer_and_a_whole_request_leaves_the_input_open() {
    for answered in [false, true] {
        let (mut out, rpc) = narrow();
        let by = Instant::now() + LIMIT;
        let asking = asking(&rpc, by);
        tokio::time::advance(JUST_BEFORE).await;

        assert_eq!(line(&mut out).await, json!({"id":1,"method":"take","params":{}}));
        if answered {
            rpc.answered(&json!({"id":1,"result":"taken"}));
        }

        let answer = given(asking).await;
        if answered {
            assert_eq!(answer.unwrap(), "taken");
        } else {
            assert!(matches!(answer, Err(AgentError::NoAnswer)), "{answer:?}");
            assert_eq!(Instant::now(), by, "not another limit from when it was sent");
        }
        let (sent, next) = tokio::join!(rpc.notify("next", json!({})), line(&mut out));
        sent.unwrap();
        assert_eq!(next, json!({"method":"next","params":{}}));
    }
}

#[tokio::test(start_paused = true)]
async fn a_request_given_up_before_its_turn_to_be_sent_leaves_the_message_ahead_of_it_whole() {
    let (mut out, rpc) = narrow();
    let ahead = tokio::spawn({
        let rpc = Arc::clone(&rpc);
        async move { rpc.notify("ahead", json!({})).await }
    });
    out.fill_buf().await.unwrap();

    let asking = asking(&rpc, Instant::now() + LIMIT);
    tokio::time::advance(JUST_BEFORE).await;
    assert!(!asking.is_finished());

    let answer = given(asking).await;

    assert!(matches!(answer, Err(AgentError::NoAnswer)), "{answer:?}");
    assert_eq!(line(&mut out).await, json!({"method":"ahead","params":{}}));
    ahead.await.unwrap().unwrap();
    let (sent, next) = tokio::join!(rpc.notify("next", json!({})), line(&mut out));
    sent.unwrap();
    assert_eq!(next, json!({"method":"next","params":{}}), "nothing of the request came between them");
}
