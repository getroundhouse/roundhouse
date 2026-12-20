//! What an MCP server is asked, as a client of each version of MCP asks it: one on 2026-07-28, which says who it is
//! with each message, and one on the last version with a handshake, for a server that takes none since.

use serde_json::{Value, json};

const VERSION: &str = "2026-07-28";

pub(crate) const VERSION_WITH_HANDSHAKE: &str = "2025-11-25";

pub(crate) const VERSION_HEADER: &str = "mcp-protocol-version";

pub(crate) struct Message {
    pub(crate) headers: &'static [(&'static str, &'static str)],
    pub(crate) body: Value,
}

impl Message {
    pub(crate) const EVERY_HAS: [(&'static str, &'static str); 2] =
        [("accept", "application/json, text/event-stream"), ("content-type", "application/json")];

    pub(crate) fn discover() -> Self {
        Self { headers: &[(VERSION_HEADER, VERSION), ("mcp-method", "server/discover")], body: of("server/discover") }
    }

    pub(crate) fn list_tools() -> Self {
        Self { headers: &[(VERSION_HEADER, VERSION), ("mcp-method", "tools/list")], body: of("tools/list") }
    }

    pub(crate) fn initialize() -> Self {
        let params = json!({"protocolVersion": VERSION_WITH_HANDSHAKE, "clientInfo": client(), "capabilities": {}});
        Self { headers: &[], body: request("initialize", &params) }
    }

    pub(crate) fn initialized() -> Self {
        Self { headers: &[], body: json!({"jsonrpc": "2.0", "method": "notifications/initialized"}) }
    }

    pub(crate) fn list_tools_after_handshake() -> Self {
        Self { headers: &[], body: request("tools/list", &json!({})) }
    }
}

/// Whether `status` refuses what was asked rather than who asked, as a server that doesn't take this version may, so
/// it's asked again as a client of the last version with a handshake, as MCP orders.
pub(crate) fn refuses_what_was_asked(status: u16) -> bool {
    matches!(status, 400 | 404 | 405 | 406 | 415 | 422)
}

fn of(method: &str) -> Value {
    let about = json!({
        "io.modelcontextprotocol/protocolVersion": VERSION,
        "io.modelcontextprotocol/clientInfo": client(),
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    request(method, &json!({"_meta": about}))
}

/// Each is the only request on its connection, so all have the same ID.
fn request(method: &str, params: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
}

fn client() -> Value {
    json!({"name": "roundhouse", "version": env!("CARGO_PKG_VERSION")})
}
