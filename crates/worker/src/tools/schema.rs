//! JSON Schema fields shared by the project reads and proposal tools.
use serde_json::{Value, json};

pub(super) fn object(required: &[&str], properties: Value) -> Value {
    let mut schema = json!({"type":"object", "additionalProperties":false});
    schema["properties"] = properties;
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    schema
}

pub(super) fn choices(values: &[&str]) -> Value {
    json!({"type":"string", "enum":values})
}

pub(super) fn nonempty(items: Value) -> Value {
    let mut schema = json!({"type":"array", "minItems":1});
    schema["items"] = items;
    schema
}

pub(super) fn text() -> Value {
    json!({"type":"string"})
}

pub(super) fn positive() -> Value {
    json!({"type":"integer", "minimum":1})
}

pub(super) fn flag() -> Value {
    json!({"type":"boolean", "const":true})
}

pub(super) fn timestamp() -> Value {
    json!({"type":"string", "format":"date-time", "pattern":r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$"})
}

const ID: &str = r"(?:[^/?#%\s]|%[a-fA-F0-9]{2})+";

pub(super) fn link(kind: &str) -> Value {
    json!({"type":"string", "pattern":format!("^roundhouse://{kind}/{ID}$")})
}

pub(super) fn in_chat(kind: &str) -> Value {
    link(&format!("chat/{ID}/{kind}"))
}
