use hyper::header::{ACCEPT, HeaderMap};
use hyper::{Response, StatusCode};
use protocol::mcp::{Answer, Code, Reply, Request, RpcError, Said, VERSION};
use protocol::worker::TOOLS_SERVER;
use protocol::worker::catalog::fingerprint;
use serde_json::Value;

use super::connection::{built_in, headers_of};
use super::{AnswerBody, empty, events};
use crate::tools::changes::Seen;
use crate::tools::{Caller, Tools, mcp};

const LISTEN: &str = "subscriptions/listen";

pub(super) async fn respond(
    tools: &Tools,
    caller: &Caller,
    turn: Option<u64>,
    headers: &HeaderMap,
    body: &[u8],
) -> Response<AnswerBody> {
    let head = headers_of(headers);
    let method = match (&head.version, &head.method) {
        (Said::Value(version), Said::Value(method)) if version == VERSION => Some(method.as_str()),
        _ => None,
    };
    if method == Some(LISTEN) {
        let request = match Request::read(&head, body) {
            Ok(request) => request,
            Err(reply) => return built_in(caller, TOOLS_SERVER, (*reply).into()),
        };
        return listen(tools, caller, headers, request);
    }

    let questions = caller.questions.for_request(&head, body);
    let mut reply = mcp::forward(&tools.hub, caller, turn, &head, body, questions).await;
    if reply.status == 200
        && let Some(result) = reply.body.as_mut().and_then(|v| v.get_mut("result"))
    {
        match method {
            Some("tools/list") if result["tools"].is_array() => {
                let seen =
                    Seen { fingerprint: fingerprint(&result["tools"]), questions: questions == Some(caller.run) };
                caller.last_list.send_if_modified(|last| last.replace(seen) != Some(seen));
            }
            Some("server/discover") => {
                if let Some(caps) = result.pointer_mut("/capabilities/tools").and_then(Value::as_object_mut) {
                    caps.insert("listChanged".into(), Value::Bool(true));
                }
            }
            _ => {}
        }
    }
    built_in(caller, TOOLS_SERVER, reply)
}

fn listen(tools: &Tools, caller: &Caller, headers: &HeaderMap, request: Request) -> Response<AnswerBody> {
    if !accepts_events(headers) {
        return empty(StatusCode::NOT_ACCEPTABLE);
    }
    let Ok(listen) = events::Subscription::read(&request.id, request.params.into()) else {
        let error =
            RpcError::new(Code::InvalidParams, "subscriptions/listen needs a request ID and notification filter");
        let reply = Reply::Answer(Answer { id: request.id, outcome: Err(error) });
        return built_in(caller, TOOLS_SERVER, reply.into());
    };
    if caller.listings.is_closed() {
        return empty(StatusCode::FORBIDDEN);
    }
    events::stream(caller.changes(&tools.catalog), listen)
}

fn accepts_events(headers: &HeaderMap) -> bool {
    headers.get_all(ACCEPT).iter().filter_map(|v| v.to_str().ok()).any(|accept| {
        accept.split(',').any(|mime| {
            let mut parts = mime.split(';');
            parts.next().is_some_and(|v| v.trim().eq_ignore_ascii_case("text/event-stream"))
                && !parts.any(|p| p.trim().strip_prefix("q=").and_then(|q| q.parse::<f32>().ok()) == Some(0.0))
        })
    })
}
