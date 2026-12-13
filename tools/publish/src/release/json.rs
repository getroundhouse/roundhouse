//! JSON with each object's fields in the order they were written. vpk writes fields this tool doesn't know, and a feed
//! is published as it was merged, so a release the feed keeps is written back as it was read.

use std::fmt;

use anyhow::Context as _;
use serde::de::{Error, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

#[derive(Clone, Debug)]
pub(crate) enum Json {
    Object(Vec<(String, Json)>),
    Array(Vec<Json>),
    /// What holds no field: a string, a number, true, false or null.
    Plain(Value),
}

impl Json {
    pub(crate) fn parse(text: &[u8]) -> anyhow::Result<Self> {
        serde_json::from_slice(text).context("it isn't JSON")
    }

    /// With nothing between its parts, as a feed is published.
    pub(crate) fn compact(&self) -> anyhow::Result<Vec<u8>> {
        serde_json::to_vec(self).context("writing JSON")
    }

    pub(crate) fn object(fields: impl IntoIterator<Item = (&'static str, Json)>) -> Self {
        Json::Object(fields.into_iter().map(|(name, value)| (name.to_owned(), value)).collect())
    }

    pub(crate) fn of_text(text: &str) -> Self {
        Json::Plain(Value::from(text))
    }

    pub(crate) fn of_number(number: u64) -> Self {
        Json::Plain(Value::from(number))
    }

    pub(crate) fn get(&self, field: &str) -> Option<&Json> {
        let Json::Object(fields) = self else { return None };
        fields.iter().find(|(name, _)| name == field).map(|(_, value)| value)
    }

    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Json::Plain(Value::String(text)) => Some(text),
            _ => None,
        }
    }

    /// A whole number that isn't negative, and nothing a number was written as, such as `"3"` or `true`.
    pub(crate) fn number(&self) -> Option<u64> {
        match self {
            Json::Plain(value) => value.as_u64(),
            _ => None,
        }
    }

    /// Sets an object's field where it is, or adds it after the rest.
    pub(crate) fn set(&mut self, field: &str, value: Json) {
        let Json::Object(fields) = self else { return };
        match fields.iter().position(|(name, _)| name == field) {
            Some(at) => fields[at].1 = value,
            None => fields.push((field.to_owned(), value)),
        }
    }

    /// The same JSON with no order to its fields, which is how two are compared.
    fn unordered(&self) -> Value {
        match self {
            Json::Object(fields) => {
                Value::Object(fields.iter().map(|(name, value)| (name.clone(), value.unordered())).collect())
            }
            Json::Array(items) => Value::Array(items.iter().map(Json::unordered).collect()),
            Json::Plain(value) => value.clone(),
        }
    }
}

impl PartialEq for Json {
    fn eq(&self, other: &Self) -> bool {
        self.unordered() == other.unordered()
    }
}

impl Serialize for Json {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Json::Object(fields) => serializer.collect_map(fields.iter().map(|(name, value)| (name, value))),
            Json::Array(items) => serializer.collect_seq(items),
            Json::Plain(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Reading)
    }
}

struct Reading;

impl<'de> Visitor<'de> for Reading {
    type Value = Json;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("JSON")
    }

    fn visit_bool<E: Error>(self, value: bool) -> Result<Json, E> {
        Ok(Json::Plain(Value::from(value)))
    }

    fn visit_i64<E: Error>(self, value: i64) -> Result<Json, E> {
        Ok(Json::Plain(Value::from(value)))
    }

    fn visit_u64<E: Error>(self, value: u64) -> Result<Json, E> {
        Ok(Json::Plain(Value::from(value)))
    }

    fn visit_f64<E: Error>(self, value: f64) -> Result<Json, E> {
        Ok(Json::Plain(Value::from(value)))
    }

    fn visit_str<E: Error>(self, value: &str) -> Result<Json, E> {
        Ok(Json::Plain(Value::from(value)))
    }

    fn visit_unit<E: Error>(self) -> Result<Json, E> {
        Ok(Json::Plain(Value::Null))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Json, A::Error> {
        let mut held = Vec::new();
        while let Some(item) = items.next_element()? {
            held.push(item);
        }
        Ok(Json::Array(held))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Json, A::Error> {
        let mut held = Vec::new();
        while let Some(field) = fields.next_entry::<String, Json>()? {
            held.push(field);
        }
        Ok(Json::Object(held))
    }
}
