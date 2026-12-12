//! A call's input to a tool of the browser's or the computer's, read into what's asked, or why it can't be.

use serde_json::{Map, Value};

pub(super) enum Unread {
    Unknown,
    Failed(&'static str),
}

/// What the call was given, with nothing given as `null` counted as given.
pub(super) struct Input<'a>(Option<&'a Map<String, Value>>);

impl<'a> Input<'a> {
    pub(super) fn of(params: &'a Map<String, Value>) -> Self {
        Self(params.get("arguments").and_then(Value::as_object))
    }

    pub(super) fn given(&self, name: &str) -> Option<&'a Value> {
        self.0.and_then(|input| input.get(name)).filter(|value| !value.is_null())
    }

    pub(super) fn text(&self, name: &str, why: &'static str) -> Result<Option<String>, Unread> {
        match self.given(name) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(Unread::Failed(why)),
        }
    }

    pub(super) fn needed(&self, name: &str, why: &'static str, missing: &'static str) -> Result<String, Unread> {
        self.text(name, why)?.ok_or(Unread::Failed(missing))
    }
}

/// A number, which a model sometimes gives as text.
pub(super) fn number_of(given: &Value) -> Option<u64> {
    given.as_u64().or_else(|| given.as_str().and_then(|text| text.trim().parse().ok()))
}
