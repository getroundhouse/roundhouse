use serde_json::Value;

pub(super) fn time(ms: i64) -> String {
    format!("{:.3}", jiff::Timestamp::from_millisecond(ms).unwrap_or_default())
}

/// Only for optional fields of this object. Requested lists and known absences are set separately.
pub(super) fn optional(mut value: Value) -> Value {
    if let Some(map) = value.as_object_mut() {
        map.retain(|_, v| !v.is_null() && !v.as_array().is_some_and(Vec::is_empty));
    }
    value
}
