//! What each test of the servers the worker answers itself sends them, and how it reads what they answer.

use std::path::Path;
use std::sync::Arc;

use protocol::client::ApiError;
pub(super) use protocol::fixtures::mcp::{body, code, headers, offering_tasks, request, said};
use protocol::worker::{AskAnswer, AskReply, WorkerAsk, WorkerFrame};
use tokio::sync::mpsc;

use super::*;
use crate::tools::{Caller, Tools};

pub(super) fn asks() -> (Arc<Asks>, mpsc::Receiver<crate::asks::QueuedAsk>) {
    let (frames, sent) = mpsc::channel(8);
    (Arc::new(Asks::new(frames)), sent)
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
    Caller {
        questions: agents::ChatQuestions::default(),
        listings: tokio::sync::mpsc::channel(1).0,
        session_id: "s".into(),
        worktree: worktree.to_path_buf(),
    }
}

pub(super) fn caller() -> Caller {
    caller_in(Path::new("/no/worktree"))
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
    match wire::local(served, tools, caller, headers, body).await {
        Reply::Answer(answer) => answer,
        Reply::Accepted => panic!("a request is answered"),
    }
}
