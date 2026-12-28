use serde_json::{Value, json};

use crate::mcp::{Answer, CAPABILITIES_KEY, Code, Headers, Said, TASKS, VERSION, VERSION_KEY};

pub fn headers(method: &str, name: Option<&str>) -> Headers {
    Headers {
        version: Said::Value(VERSION.into()),
        method: Said::Value(method.into()),
        name: name.map_or(Said::Nothing, |name| Said::Value(name.into())),
    }
}

pub fn request(method: &str, params: &Value) -> Vec<u8> {
    current(method, params).to_string().into_bytes()
}

pub fn current(method: &str, params: &Value) -> Value {
    let mut params = params.clone();
    params["_meta"] = json!({ VERSION_KEY: VERSION, "io.modelcontextprotocol/clientCapabilities": {} });
    json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params })
}

/// A request as the Claude CLI sends one, offering tasks and naming the agent's call.
pub fn offering_tasks(method: &str, params: &Value) -> Vec<u8> {
    let mut body = current(method, params);
    body["params"]["_meta"][CAPABILITIES_KEY] = json!({ "extensions": { TASKS: {} } });
    body["params"]["_meta"]["claudecode/toolUseId"] = json!("toolu_1");
    body.to_string().into_bytes()
}

pub fn said() -> Headers {
    Headers { version: Said::Value(crate::mcp::LEGACY.into()), method: Said::Nothing, name: Said::Nothing }
}

pub fn body(method: &str, params: &Value) -> Vec<u8> {
    json!({"jsonrpc":"2.0","id":4,"method":method,"params":params}).to_string().into_bytes()
}

#[expect(clippy::expect_used, reason = "the test expects a refusal")]
pub fn code(answer: &Answer) -> Code {
    answer.outcome.as_ref().map(|_| ()).map_err(|e| e.code).expect_err("it was refused")
}
