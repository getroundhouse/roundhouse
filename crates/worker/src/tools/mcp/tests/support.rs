//! What each test of the servers the worker answers itself sends them, and how it reads what they answer.

use std::path::Path;
use std::sync::Arc;

use protocol::client::ApiError;
use protocol::worker::{AskAnswer, AskReply, WorkerAsk, WorkerFrame};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::*;
use crate::tools::{Caller, Tools};

pub(super) fn asks() -> (Arc<Asks>, mpsc::Receiver<crate::asks::QueuedAsk>) {
    let (frames, sent) = mpsc::channel(8);
    (Arc::new(Asks::new(frames)), sent)
}

pub(super) fn headers(method: &str, name: Option<&str>) -> Headers {
    Headers {
        version: Said::Value(VERSION.into()),
        method: Said::Value(method.into()),
        name: name.map_or(Said::Nothing, |name| Said::Value(name.into())),
    }
}

pub(super) fn request(method: &str, params: &Value) -> Vec<u8> {
    let mut params = params.clone();
    params["_meta"] = json!({ VERSION_KEY: VERSION, "io.modelcontextprotocol/clientCapabilities": {} });
    serde_json::to_vec(&json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params })).unwrap()
}

/// A request as the Claude CLI sends one, offering tasks and naming the agent's call.
pub(super) fn offering_tasks(method: &str, params: &Value) -> Vec<u8> {
    let mut body: Value = serde_json::from_slice(&request(method, params)).unwrap();
    body["params"]["_meta"][CAPABILITIES_KEY] = json!({ "extensions": { TASKS: {} } });
    body["params"]["_meta"]["claudecode/toolUseId"] = json!("toolu_1");
    serde_json::to_vec(&body).unwrap()
}

pub(super) async fn hub_answers(
    asks: &Asks,
    sent: &mut mpsc::Receiver<crate::asks::QueuedAsk>,
    reply: Result<AskReply, ApiError>,
) -> WorkerAsk {
    // Within a time, so a request answered without asking fails the test rather than holding it.
    let asked = tokio::time::timeout(std::time::Duration::from_secs(5), sent.recv()).await;
    let Ok(Some(WorkerFrame::Ask { id, session_id, ask, .. })) = asked.map(|ask| ask.map(|queued| queued.frame)) else {
        panic!("the hub wasn't asked")
    };
    assert_eq!(session_id.as_str(), "s");
    asks.answer(AskAnswer { answer: id, outcome: reply.into() });
    ask
}

pub(super) fn caller_in(worktree: &Path) -> Caller {
    Caller { listings: tokio::sync::mpsc::channel(1).0, session_id: "s".into(), worktree: worktree.to_path_buf() }
}

pub(super) fn caller() -> Caller {
    caller_in(Path::new("/no/worktree"))
}

pub(super) async fn answered(asks: &Arc<Asks>, headers: &Headers, body: &[u8]) -> Answer {
    answered_by(asks, &caller(), headers, body).await
}

pub(super) async fn answered_by(asks: &Arc<Asks>, caller: &Caller, headers: &Headers, body: &[u8]) -> Answer {
    answered_at(Served::Roundhouse, asks, caller, headers, body).await
}

pub(super) async fn answered_at(
    served: Served,
    asks: &Arc<Asks>,
    caller: &Caller,
    headers: &Headers,
    body: &[u8],
) -> Answer {
    answered_with(served, &Tools::for_a_test(asks.clone()), caller, headers, body).await
}

pub(super) async fn answered_with(
    served: Served,
    tools: &Tools,
    caller: &Caller,
    headers: &Headers,
    body: &[u8],
) -> Answer {
    match answer(served, tools, caller, headers, body).await {
        Reply::Answer(answer) => answer,
        Reply::Accepted => panic!("a request is answered"),
    }
}

pub(super) fn code(answer: &Answer) -> Code {
    answer.outcome.as_ref().map(|_| ()).map_err(|e| e.code).expect_err("it was refused")
}
