//! Shared checks on the OTLP envelopes and scalar attributes.
use opentelemetry_proto::tonic::common::v1::{InstrumentationScope, KeyValue};
use opentelemetry_proto::tonic::resource::v1::Resource;
use prost::Message;

pub(super) fn resource() -> Resource {
    let service = opentelemetry::KeyValue::new("service.name", "roundhouse-ios");
    Resource { attributes: vec![KeyValue::from(&service)], ..Default::default() }
}

pub(super) fn scope(name: &str) -> InstrumentationScope {
    InstrumentationScope { name: name.into(), ..Default::default() }
}

pub(super) fn decode<T: Message + Default>(bytes: &[u8]) -> Option<T> {
    if bytes.is_empty() || bytes.len() > crate::MAX_BATCH_BYTES {
        return None;
    }
    T::decode(bytes).ok()
}

pub(super) fn outcome(how: &str) -> bool {
    matches!(how, "heard" | "nothing_heard" | "cancelled" | "field_gone" | "failed")
}

pub(super) fn timestamp(time: u64) -> bool {
    time > 0 && i64::try_from(time).is_ok()
}

pub(super) fn fields(
    attributes: &[KeyValue],
    accepts: impl Fn(&str, &opentelemetry_proto::tonic::common::v1::any_value::Value) -> bool,
) -> bool {
    let mut seen = std::collections::HashSet::new();
    attributes.iter().all(|kv| {
        seen.insert(&kv.key)
            && kv.key_strindex == 0
            && kv.value.as_ref().and_then(|a| a.value.as_ref()).is_some_and(|value| accepts(&kv.key, value))
    })
}
