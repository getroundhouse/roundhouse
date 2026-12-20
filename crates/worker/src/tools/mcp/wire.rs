use protocol::client::ErrorCode;
use protocol::mcp::{Answer, Code, Headers, Reply, Request, Response, RpcError, Server};
use protocol::worker::ForwardMcp;
use serde_json::Value;

use super::super::hub::Link;
use super::super::{Caller, Tools, browser, computer};
use super::{Called, Served};
use crate::asks::Asks;

pub(in super::super) async fn forward(asks: &Asks, caller: &Caller, headers: Headers, body: &[u8]) -> Response {
    let Ok(body) = std::str::from_utf8(body) else {
        return Reply::Answer(Answer { id: Value::Null, outcome: Err(RpcError::new(Code::Parse, "that isn't UTF-8")) })
            .into();
    };
    let question_run = caller.questions.for_request(&headers, body.as_bytes());
    let request = ForwardMcp {
        question_run,
        headers: headers.clone(),
        body: body.to_owned(),
        key: uuid::Uuid::new_v4().to_string().into(),
    };
    let failure = match asks.forward(caller.session_id.clone(), &caller.worktree, request).await {
        Ok(Ok(response)) => return response,
        Ok(Err(error)) if error.code == ErrorCode::Unsupported => {
            Called::error("unsupported", "Update the hub to use Roundhouse's tools.")
        }
        Ok(Err(_)) => Called::error("refused", "Roundhouse refused the request from this chat."),
        Err(why) => Called::error(
            "unconfirmed",
            format!(
                "Roundhouse couldn't confirm the result because {why}. A change may have succeeded. Don't repeat a call that could make a second change."
            ),
        ),
    };
    let request = match Request::read(&headers, body.as_bytes()) {
        Ok(request) => request,
        Err(reply) => return (*reply).into(),
    };
    let outcome = if request.method == "tools/call" {
        Ok(failure.result(request.legacy))
    } else {
        Err(RpcError::new(Code::Internal, failure.text))
    };
    Reply::Answer(Answer { id: request.id, outcome }).into()
}

pub(in super::super) async fn local<H>(
    served: Served,
    tools: &Tools<H>,
    link: Link<'_>,
    caller: &Caller,
    headers: &Headers,
    body: &[u8],
) -> Reply {
    let request = match Request::read(headers, body) {
        Ok(request) => request,
        Err(reply) => return *reply,
    };
    let Request { id, method, params, legacy } = request;
    let (instructions, definitions): (&str, fn() -> Vec<Value>) = match served {
        Served::Browser => (browser::INSTRUCTIONS, browser::definitions),
        Served::Computer => (computer::INSTRUCTIONS, computer::definitions),
    };
    let description = Server { name: served.name(), build: tools.build, instructions, tasks: false, skills: false };
    let outcome = match method.as_str() {
        "tools/call" => {
            let answer = match (served, link) {
                (Served::Browser, Link::Six(asks)) => browser::call(asks, &caller.session_id, &params).await,
                (Served::Browser, Link::Seven(_)) => Err(RpcError::new(Code::Internal, "Browser unavailable")),
                (Served::Computer, link) => computer::call(&tools.computers, link, caller, &params).await,
            };
            answer.map(|call| call.result(legacy))
        }
        _ => description.describe(&method, legacy, definitions),
    };
    Reply::Answer(Answer { id, outcome })
}
