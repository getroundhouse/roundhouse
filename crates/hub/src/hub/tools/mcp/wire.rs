use std::sync::Arc;

use protocol::mcp::{Answer, Headers, Reply, Request, Response, Server, task_in};
use protocol::model::Session;
use protocol::worker::{ForwardMcp, TOOLS_SERVER};
use serde_json::{Map, Value, json};

use super::roundhouse::Tool;
use super::{Caller, Code, RpcError, instructions, pull_request, pull_requests, review, roundhouse, wait};
use crate::hub::Hub;
use crate::worker_link::WorkerLink;

pub(in super::super) async fn answer(
    hub: &Arc<Hub>,
    link: &WorkerLink,
    session: &Session,
    ForwardMcp { headers, body, key, question_run }: ForwardMcp,
) -> Response {
    let caller = Caller { hub, session, link, key };
    serve(&caller, &headers, body.as_bytes(), question_run).await.into()
}

pub(super) async fn serve(
    caller: &Caller<'_>,
    headers: &Headers,
    body: &[u8],
    question_run: Option<protocol::model::RunId>,
) -> Reply {
    let Request { id, method, mut params, legacy } = match Request::read(headers, body) {
        Ok(request) => request,
        Err(reply) => return *reply,
    };
    // Antigravity adds its display label to the arguments. Leave nested fields and actual typos to the tool.
    if method == "tools/call"
        && let Some(args) = params.get_mut("arguments").and_then(Value::as_object_mut)
        && args.get("toolSummary").is_some_and(Value::is_string)
    {
        args.remove("toolSummary");
    }
    if method == "tools/call"
        && params.get("name").and_then(Value::as_str).is_some_and(protocol::worker::is_question_tool)
        && !caller
            .session
            .agent_capabilities
            .as_ref()
            .is_some_and(|current| Some(current.run) == question_run && current.claims.asking.chat_questions.is_some())
    {
        let denied = super::Called::error("refused", protocol::worker::ASK_PARENT);
        return Reply::Answer(Answer { id, outcome: Ok(denied.result(legacy)) });
    }
    let outcome = request(caller, &method, &params, legacy, question_run.is_some()).await;
    Reply::Answer(Answer { id, outcome })
}

async fn request(
    caller: &Caller<'_>,
    method: &str,
    params: &Map<String, Value>,
    legacy: bool,
    can_ask: bool,
) -> Result<Value, RpcError> {
    let server = Server {
        name: TOOLS_SERVER,
        build: caller.hub.build(),
        instructions: if legacy { instructions::LEGACY } else { instructions::CURRENT },
        tasks: true,
        skills: true,
    };
    match method {
        "skills/list" if !legacy => Ok(Server::cacheable(legacy, "skills", json!([review::entry()]))),
        "skills/get" if !legacy => {
            review::check_uri(params)?;
            Ok(Server::cacheable(legacy, "skill", review::entry()))
        }
        "resources/list" => Ok(Server::cacheable(legacy, "resources", json!([review::resource()]))),
        "resources/templates/list" => Ok(Server::cacheable(legacy, "resourceTemplates", json!([]))),
        "resources/read" => {
            review::check_uri(params)?;
            Ok(Server::cacheable(legacy, "contents", json!([review::contents()])))
        }
        "tools/call" => {
            let tool = named(params.get("name").and_then(Value::as_str), legacy)?;
            Ok(tool.call(caller, params).await.result(legacy))
        }
        // Goes at worker protocol 8: a resumed CLI can still ask about a wait an older worker started.
        "tasks/get" if !legacy => wait::get(caller, task_in(params, method)?).await,
        "tasks/update" if !legacy => {
            wait::get(caller, task_in(params, method)?).await?;
            Ok(json!({"resultType":"complete"}))
        }
        "tasks/cancel" if !legacy => wait::cancel(caller, task_in(params, method)?).await,
        _ => server.describe(method, legacy, || definitions(legacy, can_ask)),
    }
}

fn definitions(legacy: bool, can_ask: bool) -> Vec<Value> {
    roundhouse::listed(if legacy { pull_request::definition() } else { pull_requests::definition() }, can_ask)
}

fn named(name: Option<&str>, legacy: bool) -> Result<Tool, RpcError> {
    if let Some(tool) = name.and_then(Tool::named)
        && (!legacy || tool != Tool::PullRequests)
    {
        return Ok(tool);
    }
    let why = if legacy {
        let tools = definitions(true, false);
        let offered: Vec<_> = tools.iter().filter_map(|tool| tool["name"].as_str()).collect();
        format!("this protocol offers only {}", offered.join(", "))
    } else if let Some(name) = name {
        format!("there's no tool called {name}")
    } else {
        "a call names its tool".to_owned()
    };
    Err(RpcError::new(Code::InvalidParams, why))
}
