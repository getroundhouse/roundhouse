use serde_json::{Map, Value, json};

pub const LEGACY: &str = "2025-06-18";

/// The MCP version with stateless discovery and tasks.
pub const VERSION: &str = "2026-07-28";

pub const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";

pub const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";

pub const TASKS: &str = "io.modelcontextprotocol/tasks";

#[rrpc::message(open = Self::Unreadable)]
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Said {
    #[n(1)]
    Nothing,
    #[n(2)]
    Value(#[n(1)] String),
    /// Not text, or not text in the encoding its header allows.
    #[serde(other)]
    #[n(3)]
    Unreadable,
}

#[rrpc::message]
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Headers {
    #[n(1)]
    pub version: Said,
    #[n(2)]
    pub method: Said,
    #[n(3)]
    pub name: Said,
}

pub enum Reply {
    /// A notification, which nothing answers.
    Accepted,
    Answer(Answer),
}

pub struct Answer {
    /// The request's ID, or `null` when it couldn't be read.
    pub id: Value,
    pub outcome: Result<Value, RpcError>,
}

impl Answer {
    pub fn to_json(&self) -> Value {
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
pub enum Code {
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
pub struct RpcError {
    pub code: Code,
    pub(super) message: String,
    pub(super) data: Option<Value>,
}

impl RpcError {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), data: None }
    }

    fn needs_tasks() -> Self {
        Self {
            code: Code::MissingCapability,
            message: "Missing required client capability: this needs MCP's tasks extension".into(),
            data: Some(json!({ "requiredCapabilities": { "extensions": { TASKS: {} } } })),
        }
    }
}

pub struct Request {
    pub id: Value,
    pub method: String,
    pub params: Map<String, Value>,
    pub legacy: bool,
}

impl Request {
    /// A notification or a malformed request has its reply already.
    pub fn read(headers: &Headers, body: &[u8]) -> Result<Self, Box<Reply>> {
        let message: Value = match serde_json::from_slice(body) {
            Ok(message) => message,
            Err(e) => return Err(Box::new(refused(Value::Null, Code::Parse, format!("that isn't JSON: {e}")))),
        };
        let Value::Object(mut message) = message else {
            return Err(Box::new(refused(Value::Null, Code::InvalidRequest, "a message is an object")));
        };
        let id = match message.remove("id") {
            None => None,
            Some(id @ (Value::String(_) | Value::Number(_))) => Some(id),
            Some(_) => {
                return Err(Box::new(refused(
                    Value::Null,
                    Code::InvalidRequest,
                    "a request's ID is a string or a number",
                )));
            }
        };
        let method = message.remove("method");
        let (Some(Value::String(method)), Some("2.0")) = (method, message.get("jsonrpc").and_then(Value::as_str))
        else {
            return Err(Box::new(refused(
                id.unwrap_or(Value::Null),
                Code::InvalidRequest,
                "a JSON-RPC 2.0 request names its method",
            )));
        };
        let Some(id) = id else { return Err(Box::new(Reply::Accepted)) };
        let params = match message.remove("params") {
            Some(Value::Object(params)) => params,
            _ => Map::new(),
        };

        let legacy = method == "initialize" || matches!(&headers.version, Said::Value(v) if v == LEGACY);
        if let Err(error) = check(headers, &method, &params, legacy) {
            return Err(Box::new(Reply::Answer(Answer { id, outcome: Err(error) })));
        }
        Ok(Self { id, method, params, legacy })
    }
}

fn refused(id: Value, code: Code, message: impl Into<String>) -> Reply {
    Reply::Answer(Answer { id, outcome: Err(RpcError::new(code, message)) })
}

fn check(headers: &Headers, name: &str, params: &Map<String, Value>, legacy: bool) -> Result<(), RpcError> {
    if name == "initialize" {
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        if headers.version != Said::Nothing {
            agrees("MCP-Protocol-Version", &headers.version, requested)?;
        }
        if requested != Some(LEGACY) {
            return Err(unsupported(requested));
        }
        return Ok(());
    }
    if legacy {
        return agrees("MCP-Protocol-Version", &headers.version, Some(LEGACY));
    }
    agrees("MCP-Protocol-Version", &headers.version, version(params))?;
    agrees("Mcp-Method", &headers.method, Some(name))?;
    let names_a_task = matches!(name, "tasks/get" | "tasks/update" | "tasks/cancel");
    if name == "tools/call" {
        agrees("Mcp-Name", &headers.name, params.get("name").and_then(Value::as_str))?;
    } else if name == "resources/read" {
        agrees("Mcp-Name", &headers.name, params.get("uri").and_then(Value::as_str))?;
    } else if names_a_task && headers.name != Said::Nothing {
        // Only when it's sent: the Claude CLI cancels the task of a call interrupted as it was answered without one,
        // which refusing would leave the wait running.
        agrees("Mcp-Name", &headers.name, task(params))?;
    }
    match version(params) {
        Some(VERSION) => {}
        requested => return Err(unsupported(requested)),
    }
    Ok(())
}

fn version(params: &Map<String, Value>) -> Option<&str> {
    params.get("_meta")?.get(VERSION_KEY)?.as_str()
}

fn task(params: &Map<String, Value>) -> Option<&str> {
    params.get("taskId")?.as_str()
}

pub fn task_in<'a>(params: &'a Map<String, Value>, method: &str) -> Result<&'a str, RpcError> {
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
fn agrees(header: &str, said: &Said, body: Option<&str>) -> Result<(), RpcError> {
    let mismatch = |message: String| Err(RpcError::new(Code::HeaderMismatch, message));
    match (said, body) {
        (Said::Value(said), Some(body)) if said == body => Ok(()),
        (Said::Nothing, _) => mismatch(format!("the {header} header is missing")),
        (Said::Unreadable, _) => mismatch(format!("the {header} header can't be read")),
        (Said::Value(said), Some(body)) => mismatch(format!("the {header} header says {said}, and the body {body}")),
        (Said::Value(said), None) => mismatch(format!("the {header} header says {said}, and the body says nothing")),
    }
}

fn unsupported(requested: Option<&str>) -> RpcError {
    RpcError {
        code: Code::UnsupportedVersion,
        message: format!("Unsupported protocol version: this server speaks {VERSION} and {LEGACY}"),
        data: Some(json!({ "supported": [VERSION, LEGACY], "requested": requested })),
    }
}

/// The agent's call, when its CLI names it, as Claude does.
pub fn call_of(params: &Map<String, Value>) -> Option<crate::model::ToolUseId> {
    params.get("_meta").and_then(|meta| meta.get("claudecode/toolUseId")).and_then(Value::as_str).map(Into::into)
}
