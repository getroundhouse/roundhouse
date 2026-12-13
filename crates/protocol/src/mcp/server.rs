use serde_json::{Value, json};

use super::{Code, LEGACY, RpcError, TASKS, VERSION};
use crate::Build;

/// The descriptions a built-in server gives in the two MCP versions.
pub struct Server {
    pub name: &'static str,
    pub build: Build,
    pub instructions: &'static str,
    pub tasks: bool,
}

impl Server {
    /// Handles the methods that describe a server, building its tool list only when requested.
    pub fn describe(
        &self,
        method: &str,
        legacy: bool,
        definitions: impl FnOnce() -> Vec<Value>,
    ) -> Result<Value, RpcError> {
        match method {
            "initialize" => Ok(self.initialize()),
            "server/discover" if !legacy => Ok(self.discover()),
            "ping" if legacy => Ok(json!({})),
            "ping" => Ok(json!({ "resultType": "complete" })),
            "tools/list" => {
                let mut result =
                    if legacy { json!({}) } else { json!({"resultType":"complete","ttlMs":0,"cacheScope":"public"}) };
                result["tools"] = Value::Array(definitions());
                Ok(result)
            }
            _ => Err(RpcError::new(Code::MethodNotFound, format!("there's no method {method} here"))),
        }
    }

    fn initialize(&self) -> Value {
        json!({"protocolVersion":LEGACY,"capabilities":{"tools":{}},
            "serverInfo":{"name":self.name,"version":self.build.version()},"instructions":self.instructions})
    }

    fn discover(&self) -> Value {
        let mut capabilities = json!({"tools":{}});
        if self.tasks {
            capabilities["extensions"] = json!({ TASKS: {} });
        }
        json!({
            "resultType": "complete",
            "supportedVersions": [VERSION],
            "capabilities": capabilities,
            "_meta": { "io.modelcontextprotocol/serverInfo": { "name": self.name, "version": self.build.version() } },
            "instructions": self.instructions,
            "ttlMs": 0,
            "cacheScope": "public",
        })
    }
}
