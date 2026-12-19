use serde_json::{Value, json};

use super::{Code, LEGACY, RpcError, TASKS, VERSION};
use crate::Build;

/// The descriptions a built-in server gives in the two MCP versions.
pub struct Server {
    pub name: &'static str,
    pub build: Build,
    pub instructions: &'static str,
    pub tasks: bool,
    pub skills: bool,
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
            "tools/list" => Ok(Self::cacheable(legacy, "tools", Value::Array(definitions()))),
            _ => Err(RpcError::new(Code::MethodNotFound, format!("there's no method {method} here"))),
        }
    }

    pub fn cacheable(legacy: bool, field: &str, value: Value) -> Value {
        let mut result =
            if legacy { json!({}) } else { json!({"resultType":"complete","ttlMs":0,"cacheScope":"public"}) };
        result[field] = value;
        result
    }

    fn capabilities(&self, legacy: bool) -> Value {
        let mut capabilities = json!({"tools":{}});
        if self.skills {
            capabilities["resources"] = json!({});
            if !legacy {
                capabilities["extensions"]["io.modelcontextprotocol/skills"] = json!({});
            }
        }
        if self.tasks && !legacy {
            capabilities["extensions"][TASKS] = json!({});
        }
        capabilities
    }

    fn initialize(&self) -> Value {
        json!({"protocolVersion":LEGACY,"capabilities":self.capabilities(true),
            "serverInfo":{"name":self.name,"version":self.build.version()},"instructions":self.instructions})
    }

    fn discover(&self) -> Value {
        json!({
            "resultType": "complete",
            "supportedVersions": [VERSION],
            "capabilities": self.capabilities(false),
            "_meta": { "io.modelcontextprotocol/serverInfo": { "name": self.name, "version": self.build.version() } },
            "instructions": self.instructions,
            "ttlMs": 0,
            "cacheScope": "public",
        })
    }
}
