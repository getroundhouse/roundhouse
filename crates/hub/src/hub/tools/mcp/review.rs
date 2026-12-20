use std::fmt::Write as _;

use ring::digest::{SHA256, digest};
use serde_json::{Map, Value, json};

use super::{Code, RpcError};

const URI: &str = "skill://roundhouse-review/SKILL.md";
const NAME: &str = "roundhouse-review";
const DESCRIPTION: &str = "Arrange an independent review or second opinion in Roundhouse, or review a change yourself.";

// MCP clients verify both the frontmatter and the exact bytes against the listing. Keep the body in a .txt
// file so a change to the instructions alone runs the checks that skip Markdown.
fn text() -> String {
    let body = include_str!("review.txt");
    format!("---\nname: {NAME}\ndescription: {DESCRIPTION}\n---\n\n{body}")
}

pub(super) fn check_uri(params: &Map<String, Value>) -> Result<(), RpcError> {
    if params.get("uri").and_then(Value::as_str) == Some(URI) {
        Ok(())
    } else {
        Err(RpcError::new(Code::InvalidParams, format!("the only resource is {URI}")))
    }
}

pub(super) fn entry() -> Value {
    let text = text();
    let mut hash = String::from("sha256:");
    for byte in digest(&SHA256, text.as_bytes()).as_ref() {
        let _ = write!(hash, "{byte:02x}");
    }
    json!({
        "uri": URI,
        "frontmatter": {"name": NAME, "description": DESCRIPTION},
        "resources": [{"uri": URI, "digest": hash, "size": text.len()}],
    })
}

pub(super) fn resource() -> Value {
    json!({"uri": URI, "name": NAME, "description": DESCRIPTION, "mimeType": "text/markdown", "size": text().len()})
}

pub(super) fn contents() -> Value {
    json!({"uri": URI, "mimeType": "text/markdown", "text": text()})
}
