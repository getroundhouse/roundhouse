//! The catalog as typed values, and the JSON `get_telemetry_schema` returns for them.

use serde::Serialize;

#[derive(Serialize)]
pub(super) struct Table {
    pub(super) name: &'static str,
    pub(super) description: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) time_column: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) receipt_column: Option<&'static str>,
    pub(super) retention: &'static str,
    pub(super) coverage: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) columns: Vec<Column>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) signals: Vec<Signal>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) joins: Vec<Join>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) examples: Vec<String>,
}

#[derive(Clone, Serialize)]
pub(super) struct Column {
    pub(super) name: &'static str,
    #[serde(rename = "type")]
    pub(super) sql_type: &'static str,
    pub(super) description: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) unit: Option<&'static str>,
}

#[derive(Serialize)]
pub(super) struct Signal {
    pub(super) kind: &'static str,
    pub(super) name: &'static str,
    pub(super) description: String,
    pub(super) predicate: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) unit: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) metric_kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) attributes: Vec<Attribute>,
}

#[derive(Serialize)]
pub(super) struct Attribute {
    pub(super) name: &'static str,
    #[serde(rename = "type")]
    pub(super) sql_type: &'static str,
    pub(super) description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) unit: Option<&'static str>,
    pub(super) sql: String,
}

#[derive(Serialize)]
pub(super) struct Join {
    pub(super) table: &'static str,
    pub(super) keys: &'static [&'static str],
    pub(super) description: &'static str,
}

impl Table {
    /// Everything but the detail: what a row means, its clocks, retention and coverage.
    pub(super) fn into_header(self) -> Self {
        Self { columns: Vec::new(), signals: Vec::new(), joins: Vec::new(), examples: Vec::new(), ..self }
    }
}

impl Column {
    pub(super) const fn new(name: &'static str, sql_type: &'static str, description: &'static str) -> Self {
        Self { name, sql_type, description, unit: None }
    }

    pub(super) const fn unit(self, unit: &'static str) -> Self {
        Self { unit: Some(unit), ..self }
    }
}
