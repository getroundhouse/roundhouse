use std::sync::LazyLock;

use protocol::mcp::{Answer, Headers, Reply, Request, Server, task_in};
use protocol::worker::TOOLS_SERVER;
use protocol::worker::catalog::{ToolCatalog, fingerprint};
use serde_json::{Map, Value, json};

use super::roundhouse::Tool;
use super::{Caller, Code, RpcError, instructions, pull_request, pull_requests, review, roundhouse, wait};
use crate::hub::Hub;

pub(in crate::hub) async fn answer(
    hub: &std::sync::Arc<Hub>,
    chat: crate::hub::ChatKey,
    from: crate::scheduling::RunCaller,
    request: protocol::worker::ForwardMcp,
) -> protocol::mcp::Response {
    let can_ask = match hub.schedulers.resident(&chat.chat_id) {
        Some(handle) if request.question_run == Some(from.run) && request.is_tool_call() => handle.can_ask(from).await,
        _ => false,
    };
    let caller = Caller { hub, chat, can_ask, from, key: request.key };
    serve(&caller, &request.headers, request.body.as_bytes(), request.question_run).await.into()
}

pub(super) async fn serve(
    caller: &Caller<'_>,
    headers: &Headers,
    body: &[u8],
    question_run: Option<protocol::model::RunId>,
) -> Reply {
    // Goes when the hub stops accepting Worker 8. Its first builds launched Codex on MCP 2025.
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
        && (!caller.can_ask || Some(caller.from.run) != question_run)
    {
        let denied = super::Called::error("refused", protocol::worker::ASK_PARENT);
        return Reply::Answer(Answer { id, outcome: Ok(denied.result(legacy)) });
    }
    // A CLI can discover tools before launch returns the run's capability claims.
    let offer_questions = question_run == Some(caller.from.run);
    let outcome = request(caller, &method, &params, legacy, offer_questions).await;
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
        // A resumed CLI can still ask about a saved wait after its original worker has gone.
        "tasks/get" if !legacy => wait::get(caller, task_in(params, method)?).await,
        "tasks/update" if !legacy => {
            wait::get(caller, task_in(params, method)?).await?;
            Ok(json!({"resultType":"complete"}))
        }
        "tasks/cancel" if !legacy => wait::cancel(caller, task_in(params, method)?).await,
        _ => server.describe(method, legacy, || definitions(legacy, can_ask)),
    }
}

#[cfg(any(test, feature = "testing"))]
static OMIT: std::sync::OnceLock<String> = std::sync::OnceLock::new();

#[cfg(any(test, feature = "testing"))]
impl Hub {
    /// Called once by the test daemon before it starts serving, to emulate a previous release.
    pub fn omit_tool_before_start(name: String) {
        let _ = OMIT.set(name);
    }
}

fn definitions(legacy: bool, can_ask: bool) -> Vec<Value> {
    let tools =
        roundhouse::listed(if legacy { pull_request::definition() } else { pull_requests::definition() }, can_ask);
    #[cfg(any(test, feature = "testing"))]
    if let Some(omit) = OMIT.get() {
        return tools.into_iter().filter(|tool| tool["name"] != omit.as_str()).collect();
    }
    tools
}

static CATALOG: LazyLock<ToolCatalog> = LazyLock::new(|| {
    let list = |questions| fingerprint(&Value::Array(definitions(false, questions)));
    ToolCatalog { tools: list(false), with_questions: list(true) }
});

impl Hub {
    pub(crate) fn tool_catalog() -> ToolCatalog {
        *CATALOG
    }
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
