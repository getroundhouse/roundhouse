use protocol::mcp::{Answer, Code, Headers, Reply, Request, Response, RpcError, Server};
use protocol::worker::ForwardMcp;
use serde_json::Value;

use super::super::{Caller, HubCalls, Tools, browser, computer};
use super::{Called, Served};
use crate::HubLinkV7;

pub(in super::super) async fn forward(
    hub: &HubCalls,
    caller: &Caller,
    turn: Option<u64>,
    headers: Headers,
    body: &[u8],
) -> Response {
    let Ok(body) = std::str::from_utf8(body) else {
        return Reply::Answer(Answer { id: Value::Null, outcome: Err(RpcError::new(Code::Parse, "that isn't UTF-8")) })
            .into();
    };
    let question_run = caller.questions.for_request(&headers, body.as_bytes());
    let request = ForwardMcp {
        turn,
        question_run,
        headers: headers.clone(),
        body: body.to_owned(),
        key: uuid::Uuid::new_v4().to_string().into(),
    };
    let failure = match hub.forward(caller, request).await {
        Ok(Ok(response)) => return response,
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

pub(in super::super) async fn local(
    served: Served,
    tools: &Tools,
    link: Option<HubLinkV7>,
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
            let answer = match served {
                Served::Browser => browser::call(&tools.hub, caller, &params).await,
                Served::Computer => computer::call(&tools.computers, link, caller, &params).await,
            };
            answer.map(|call| call.result(legacy))
        }
        _ => description.describe(&method, legacy, definitions),
    };
    Reply::Answer(Answer { id, outcome })
}
