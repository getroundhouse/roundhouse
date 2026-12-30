//! JSON Schema fields shared by the Roundhouse tools.
use serde_json::{Value, json};

pub(super) fn object(required: &[&str], properties: Value) -> Value {
    let mut schema = json!({"type":"object", "additionalProperties":false});
    schema["properties"] = properties;
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    schema
}

/// Add required fields without replacing the ones a shared object already requires.
pub(super) fn require(schema: &mut Value, fields: &[&str]) {
    if let Some(keys) = schema["required"].as_array_mut() {
        keys.extend(fields.iter().copied().map(Value::from));
    } else {
        schema["required"] = json!(fields);
    }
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

pub(super) fn nonnegative() -> Value {
    json!({"type":"integer", "minimum":0})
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

pub(super) fn until() -> Value {
    choices(&["done", "checks", "required_checks", "all_checks", "merged", "unknown"])
}

pub(super) fn failed_checks() -> Value {
    nonempty(object(
        &["name", "source"],
        json!({
            "name":text(),"source":text(),
            "required":{"type":"boolean","description":"Directly required by GitHub. A required check can depend on a job marked false. Omitted when unknown."}
        }),
    ))
}
