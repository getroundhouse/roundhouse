//! What each test of the servers the worker answers itself sends them, and how it reads what they answer.

use std::path::Path;

pub(super) use protocol::fixtures::mcp::{body, code, headers, offering_tasks, request, said};

use super::*;
use crate::tools::stand_in_hub::{Answered, Asked, Hub};
use crate::tools::{Caller, Tools};

pub(super) fn connected() -> (Tools, Hub) {
    let (calls, hub) = Hub::connected();
    (Tools::for_a_test(calls), hub)
}

pub(super) async fn hub_answers(hub: &mut Hub, answered: Answered) -> Asked {
    let call = hub.next().await;
    assert_eq!(call.chat.as_str(), "s");
    let asked = call.asked.clone();
    call.answer(answered);
    asked
}

pub(super) fn caller_in(worktree: &Path) -> Caller {
    Caller { worktree: worktree.to_path_buf(), ..Caller::for_a_test("s") }
}

pub(super) async fn answered_at(served: Served, tools: &Tools, headers: &Headers, body: &[u8]) -> Answer {
    answered_with(served, tools, &caller_in(Path::new("/no/worktree")), headers, body).await
}

pub(super) async fn answered_with(
    served: Served,
    tools: &Tools,
    caller: &Caller,
    headers: &Headers,
    body: &[u8],
) -> Answer {
    match wire::local(served, tools, tools.hub.link(), caller, headers, body).await {
        Reply::Answer(answer) => answer,
        Reply::Accepted => panic!("a request is answered"),
    }
}
