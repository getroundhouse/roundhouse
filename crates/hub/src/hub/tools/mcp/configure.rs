use protocol::client::ApiError;
use protocol::rpc::Retry;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::schema::object;
use super::{Called, Caller, call_of, key_of};

/// What a tool that changes settings takes: one of `settings`, and what every change needs.
pub(super) fn input(read: &str, mut settings: Value) -> Value {
    settings["revision"] =
        json!({"type":"string","description":format!("The revision {read} gave beside the setting you're changing.")});
    settings["reason"] = json!({"type":"string","description":"Why this is needed. The person sees it."});
    object(&["revision", "reason"], settings)
}

/// Has concurrent tries of a call share one approval. A later try finds that the setting has the value it asks for.
pub(super) async fn once<A: DeserializeOwned + Serialize>(
    caller: &Caller<'_>,
    params: &Map<String, Value>,
    method: &'static str,
    change: impl AsyncFnOnce(A) -> Result<Value, ApiError>,
) -> Called {
    let args = params.get("arguments").cloned().unwrap_or_default();
    let asked = match serde_json::from_value::<A>(args) {
        Ok(asked) => asked,
        Err(error) => return Called::error("invalid_input", error.to_string()),
    };
    let key = key_of(call_of(params).as_ref(), &caller.key);
    let retry = Retry::Keyed { method, key: key.as_str(), scope: None };
    let made = async {
        let attempt = caller.hub.settings_writes.enter(Some(caller.chat.chat_id.as_str()), retry, false, &asked)?;
        let attempt = attempt.ok_or_else(|| crate::error::internal("a change to settings needs a key"))?;
        attempt.run(async || change(asked).await).await
    };
    match made.await {
        Ok(record) => Called::record(record),
        Err(error) => Called::error("change_failed", error.message),
    }
}
