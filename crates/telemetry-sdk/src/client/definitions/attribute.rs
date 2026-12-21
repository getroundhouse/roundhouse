use opentelemetry_proto::tonic::common::v1::any_value::Value as Field;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attribute {
    pub name: String,
    #[serde(rename = "type")]
    pub value: Value,
    pub description: String,
    /// For an integer, such as `ms`.
    pub unit: Option<String>,
}

/// What the producer may export as an attribute's value.
#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    Bool,
    Int,
    IntOneOf(Vec<i64>),
    OneOf(Vec<String>),
    /// A lowercase version 4 UUID.
    Uuid,
}

impl Value {
    fn accepts(&self, value: &Field) -> bool {
        match (self, value) {
            (Self::Bool, Field::BoolValue(_)) | (Self::Int, Field::IntValue(_)) => true,
            (Self::IntOneOf(choices), Field::IntValue(n)) => choices.contains(n),
            (Self::OneOf(choices), Field::StringValue(text)) => choices.contains(text),
            (Self::Uuid, Field::StringValue(text)) => {
                uuid::Uuid::try_parse(text).is_ok_and(|id| id.get_version_num() == 4 && id.to_string() == *text)
            }
            _ => false,
        }
    }
}

/// Whether `attributes` define `key` and accept `value` for it.
pub(crate) fn admits(attributes: &[Attribute], key: &str, value: &Field) -> bool {
    attributes.iter().any(|attribute| attribute.name == key && attribute.value.accepts(value))
}
