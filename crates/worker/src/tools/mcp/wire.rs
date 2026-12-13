use protocol::Build;
use serde_json::{Map, Value, json};

use super::super::{
    browser, computer, diff_comments, follows, project, proposals, pull_request, pull_requests, wait, workspaces,
};
use super::Served;
use crate::asks::Asks;
use crate::tools::{Caller, Tools};

/// The MCP version with stateless discovery and tasks.
pub(in super::super) const VERSION: &str = "2026-07-28";

pub(super) const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";

pub(super) const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";

pub(super) const TASKS: &str = "io.modelcontextprotocol/tasks";

/// Told to the agent from its first turn, since the Claude CLI shows each tool only by name until it loads it.
/// `crate::instructions` also says when to reach for these tools, so a change to what they cover may change it too.
const INSTRUCTIONS: &str = "Read workspaces, changes and chat history across this project. Use the links tools return. \
    Roundhouse also has tools for pull requests in this workspace's repository and their lower stack \
    dependencies, for the comments the person has left on this workspace's diff, and for proposing a decision too \
    large for a question, which the person answers in a separate tab. For reading the pull requests' current state \
    or following them until their checks pass or they merge, look among these before you use `gh` or write your \
    own loop.";

#[derive(Debug, PartialEq, Eq)]
pub(in super::super) enum Said {
    Nothing,
    /// Not text, or not text in the encoding its header allows.
    Unreadable,
    Value(String),
}

#[derive(Debug)]
pub(in super::super) struct Headers {
    pub(in super::super) version: Said,
    pub(in super::super) method: Said,
    pub(in super::super) name: Said,
}

pub(in super::super) enum Reply {
    /// A notification, which nothing answers.
    Accepted,
    Answer(Answer),
}

pub(in super::super) struct Answer {
    /// The request's ID, or `null` when it couldn't be read.
    pub(super) id: Value,
    pub(in super::super) outcome: Result<Value, RpcError>,
}

impl Answer {
    pub(in super::super) fn to_json(&self) -> Value {
        match &self.outcome {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": self.id, "result": result }),
            Err(error) => {
                let mut body = json!({ "code": error.code.number(), "message": error.message });
                if let Some(data) = &error.data {
                    body["data"] = data.clone();
                }
                json!({ "jsonrpc": "2.0", "id": self.id, "error": body })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Code {
    Parse,
    InvalidRequest,
    MethodNotFound,
    InvalidParams,
    Internal,
    HeaderMismatch,
    MissingCapability,
    UnsupportedVersion,
}

impl Code {
    pub(super) fn number(self) -> i32 {
        match self {
            Code::Parse => -32700,
            Code::InvalidRequest => -32600,
            Code::MethodNotFound => -32601,
            Code::InvalidParams => -32602,
            Code::Internal => -32603,
            Code::HeaderMismatch => -32020,
            Code::MissingCapability => -32021,
            Code::UnsupportedVersion => -32022,
        }
    }
}

#[derive(Debug)]
pub(in super::super) struct RpcError {
    pub(in super::super) code: Code,
    pub(super) message: String,
    pub(super) data: Option<Value>,
}

impl RpcError {
    pub(in super::super) fn new(code: Code, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), data: None }
    }

    pub(super) fn needs_tasks() -> Self {
        Self {
            code: Code::MissingCapability,
            message: "Missing required client capability: this needs MCP's tasks extension".into(),
            data: Some(json!({ "requiredCapabilities": { "extensions": { TASKS: {} } } })),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method<'a> {
    Discover,
    Ping,
    ListTools,
    CallTool,
    GetTask,
    UpdateTask,
    CancelTask,
    Initialize,
    Other(&'a str),
}

impl<'a> Method<'a> {
    pub(super) fn named(name: &'a str) -> Self {
        match name {
            "server/discover" => Method::Discover,
            "ping" => Method::Ping,
            "tools/list" => Method::ListTools,
            "tools/call" => Method::CallTool,
            "tasks/get" => Method::GetTask,
            "tasks/update" => Method::UpdateTask,
            "tasks/cancel" => Method::CancelTask,
            "initialize" => Method::Initialize,
            other => Method::Other(other),
        }
    }
}

/// Takes only a JSON-RPC request or notification, since a client sends nothing else.
pub(in super::super) async fn answer(
    served: Served,
    tools: &Tools,
    caller: &Caller,
    headers: &Headers,
    body: &[u8],
) -> Reply {
    let message: Value = match serde_json::from_slice(body) {
        Ok(message) => message,
        Err(e) => return refused(Value::Null, Code::Parse, format!("that isn't JSON: {e}")),
    };
    let Some(message) = message.as_object() else {
        return refused(Value::Null, Code::InvalidRequest, "a message is an object");
    };
    let id = match message.get("id") {
        None => None,
        Some(id @ (Value::String(_) | Value::Number(_))) => Some(id.clone()),
        Some(_) => return refused(Value::Null, Code::InvalidRequest, "a request's ID is a string or a number"),
    };
    let method = message.get("method").and_then(Value::as_str);
    let (Some(method), Some("2.0")) = (method, message.get("jsonrpc").and_then(Value::as_str)) else {
        return refused(id.unwrap_or(Value::Null), Code::InvalidRequest, "a JSON-RPC 2.0 request names its method");
    };
    let Some(id) = id else { return Reply::Accepted };
    let params = message.get("params").and_then(Value::as_object).cloned().unwrap_or_default();
    let outcome = request(served, tools, caller, headers, method, &params).await;
    Reply::Answer(Answer { id, outcome })
}

fn refused(id: Value, code: Code, message: impl Into<String>) -> Reply {
    Reply::Answer(Answer { id, outcome: Err(RpcError::new(code, message)) })
}

async fn request(
    served: Served,
    tools: &Tools,
    caller: &Caller,
    headers: &Headers,
    name: &str,
    params: &Map<String, Value>,
) -> Result<Value, RpcError> {
    let method = Method::named(name);
    if method == Method::Initialize || matches!(&headers.version, Said::Value(v) if v == super::legacy::VERSION) {
        return super::legacy::request(served, tools, caller, headers, name, params).await;
    }
    let (asks, wait_poll) = (&*tools.asks, tools.wait_poll);
    let session_id = &caller.session_id;
    agrees("MCP-Protocol-Version", &headers.version, version(params))?;
    agrees("Mcp-Method", &headers.method, Some(name))?;
    let names_a_task = matches!(method, Method::GetTask | Method::UpdateTask | Method::CancelTask);
    if method == Method::CallTool {
        agrees("Mcp-Name", &headers.name, params.get("name").and_then(Value::as_str))?;
    } else if names_a_task && headers.name != Said::Nothing {
        // Only when it's sent: the Claude CLI cancels the task of a call interrupted as it was answered without one,
        // which refusing would leave the wait running.
        agrees("Mcp-Name", &headers.name, task(params))?;
    }
    match version(params) {
        Some(VERSION) => {}
        requested => return Err(unsupported(requested)),
    }
    match (served, method) {
        (_, Method::Discover) => Ok(discover(served, tools.build)),
        (_, Method::Ping) => Ok(json!({ "resultType": "complete" })),
        (_, Method::ListTools) => Ok(json!({
            "resultType": "complete",
            "tools": definitions(served),
            "ttlMs": 0,
            "cacheScope": "public",
        })),
        (Served::Roundhouse, Method::CallTool) => call(asks, caller, params).await,
        (Served::Browser, Method::CallTool) => {
            browser::call(asks, session_id, params).await.map(|called| called.to_json())
        }
        (Served::Computer, Method::CallTool) => {
            computer::call(&tools.computers, &tools.asks, caller, params).await.map(|called| called.to_json())
        }
        // A worker of this build starts no task, but a CLI resumed from before can ask after a wait an older one did.
        // Goes at worker protocol 8: these three, with the hub's wait asks they answer from.
        (Served::Roundhouse, Method::GetTask) => wait::get(asks, wait_poll, session_id, task_in(params, name)?).await,
        // A wait never asks for input, so there's nothing to update, but the task has to be the chat's.
        (Served::Roundhouse, Method::UpdateTask) => {
            let task = task_in(params, name)?;
            wait::get(asks, wait_poll, session_id, task).await.map(|_| json!({ "resultType": "complete" }))
        }
        (Served::Roundhouse, Method::CancelTask) => wait::cancel(asks, session_id, task_in(params, name)?).await,
        // The browser's and the computer's tools have no tasks, so they have none of their methods.
        (Served::Browser | Served::Computer, Method::GetTask | Method::UpdateTask | Method::CancelTask)
        | (_, Method::Initialize | Method::Other(_)) => {
            Err(RpcError::new(Code::MethodNotFound, format!("there's no method {name} here")))
        }
    }
}

fn version(params: &Map<String, Value>) -> Option<&str> {
    params.get("_meta")?.get(VERSION_KEY)?.as_str()
}

fn task(params: &Map<String, Value>) -> Option<&str> {
    params.get("taskId")?.as_str()
}

fn task_in<'a>(params: &'a Map<String, Value>, method: &str) -> Result<&'a str, RpcError> {
    if !takes_tasks(params) {
        return Err(RpcError::needs_tasks());
    }
    task(params).ok_or_else(|| RpcError::new(Code::InvalidParams, format!("{method} names its task")))
}

fn takes_tasks(params: &Map<String, Value>) -> bool {
    let offered = params.get("_meta").and_then(|meta| meta.get(CAPABILITIES_KEY)?.get("extensions")?.get(TASKS));
    offered.is_some_and(Value::is_object)
}

/// Whether a header says what the body does, as Streamable HTTP has every request say it twice.
pub(super) fn agrees(header: &str, said: &Said, body: Option<&str>) -> Result<(), RpcError> {
    let mismatch = |message: String| Err(RpcError::new(Code::HeaderMismatch, message));
    match (said, body) {
        (Said::Value(said), Some(body)) if said == body => Ok(()),
        (Said::Nothing, _) => mismatch(format!("the {header} header is missing")),
        (Said::Unreadable, _) => mismatch(format!("the {header} header can't be read")),
        (Said::Value(said), Some(body)) => mismatch(format!("the {header} header says {said}, and the body {body}")),
        (Said::Value(said), None) => mismatch(format!("the {header} header says {said}, and the body says nothing")),
    }
}

pub(super) fn unsupported(requested: Option<&str>) -> RpcError {
    RpcError {
        code: Code::UnsupportedVersion,
        message: format!("Unsupported protocol version: this server speaks {VERSION} and {}", super::legacy::VERSION),
        data: Some(json!({ "supported": [VERSION, super::legacy::VERSION], "requested": requested })),
    }
}

fn definitions(served: Served) -> Vec<Value> {
    match served {
        Served::Roundhouse => listed(pull_requests::definition()),
        Served::Browser => browser::definitions(),
        Served::Computer => computer::definitions(),
    }
}

/// Every tool after `reading`, the tool that reads pull requests, which differs between the versions of MCP.
pub(super) fn listed(reading: Value) -> Vec<Value> {
    let mut tools = vec![reading];
    tools.extend(follows::definitions());
    tools.push(diff_comments::definition());
    tools.extend(proposals::definitions());
    tools.push(project::definition());
    tools.extend(crate::tools::reads::definitions());
    tools.push(workspaces::definition());
    tools
}

/// Never cached for long, since the tools change with the worker's build, which can't say so as it's replaced. It
/// still says it has tasks, for a wait an older worker started, which a CLI resumed from before asks after.
///
/// Goes at worker protocol 8: the tasks extension, with the hub's wait asks.
fn discover(served: Served, build: Build) -> Value {
    let (capabilities, instructions) = match served {
        Served::Roundhouse => (json!({ "tools": {}, "extensions": { TASKS: {} } }), INSTRUCTIONS),
        Served::Browser => (json!({ "tools": {} }), browser::INSTRUCTIONS),
        Served::Computer => (json!({ "tools": {} }), computer::INSTRUCTIONS),
    };
    json!({
        "resultType": "complete",
        "supportedVersions": [VERSION],
        "capabilities": capabilities,
        "_meta": { "io.modelcontextprotocol/serverInfo": { "name": served.name(), "version": build.version() } },
        "instructions": instructions,
        "ttlMs": 0,
        "cacheScope": "public",
    })
}

async fn call(asks: &Asks, caller: &Caller, params: &Map<String, Value>) -> Result<Value, RpcError> {
    let session_id = &caller.session_id;
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Err(RpcError::new(Code::InvalidParams, "a call names its tool"));
    };
    match Tool::named(name) {
        Some(Tool::PullRequests) => Ok(pull_requests::read(asks, session_id, params).await),
        Some(Tool::Follow) => Ok(follows::follow(asks, session_id, params).await.to_json()),
        Some(Tool::StopFollowing) => Ok(follows::stop(asks, session_id, params).await.to_json()),
        Some(Tool::PullRequest) => Ok(pull_request::call(asks, session_id).await.to_json()),
        Some(Tool::DiffComments) => Ok(diff_comments::call(asks, session_id).await.to_json()),
        Some(Tool::Propose) => Ok(proposals::propose(asks, caller, params).await.to_json()),
        Some(Tool::Revise) => Ok(proposals::revise(asks, caller, params).await.to_json()),
        Some(Tool::Withdraw) => Ok(proposals::withdraw(asks, caller, params).await.to_json()),
        Some(Tool::GetProposal) => Ok(proposals::get(asks, session_id, params).await.to_json()),
        Some(Tool::Read(read)) => Ok(read.call(asks, session_id, params).await.to_json()),
        Some(Tool::GetProject) => Ok(project::call(asks, session_id).await.to_json()),
        Some(Tool::StartWorkspace) => Ok(workspaces::start(asks, caller, params).await.to_json()),
        None => Err(RpcError::new(Code::InvalidParams, format!("there's no tool called {name}"))),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    PullRequest,
    PullRequests,
    Follow,
    StopFollowing,
    DiffComments,
    Propose,
    Revise,
    Withdraw,
    GetProposal,
    GetProject,
    StartWorkspace,
    Read(&'static crate::tools::reads::Read),
}

impl Tool {
    pub(super) fn named(name: &str) -> Option<Self> {
        match name {
            pull_requests::READ => Some(Tool::PullRequests),
            follows::FOLLOW => Some(Tool::Follow),
            follows::STOP => Some(Tool::StopFollowing),
            pull_request::NAME => Some(Tool::PullRequest),
            diff_comments::NAME => Some(Tool::DiffComments),
            proposals::PROPOSE => Some(Tool::Propose),
            proposals::REVISE => Some(Tool::Revise),
            proposals::WITHDRAW => Some(Tool::Withdraw),
            proposals::GET => Some(Tool::GetProposal),
            project::NAME => Some(Tool::GetProject),
            workspaces::START => Some(Tool::StartWorkspace),
            _ => crate::tools::reads::Read::named(name).map(Tool::Read),
        }
    }
}
