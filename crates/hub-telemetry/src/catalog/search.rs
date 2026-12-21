use serde_json::Value;

use super::model::{Signal, Table};
use super::tables;

/// The tables the hub keeps, as `get_telemetry_schema` describes them.
///
/// With neither argument, a directory of every table. With a `table`, that table in full, or `None` if no table has
/// that exact name. With a `search`, the tables with a name or description containing it, ignoring case, cut down to
/// the columns and signals that match. A signal that matches keeps all its attributes, and one that doesn't keeps
/// only the attributes that do. A table that matches keeps its joins and the examples that use the text. A search
/// with no matches gives an empty list.
pub(crate) fn catalog(table: Option<&str>, search: Option<&str>) -> Option<Vec<Value>> {
    let mut found = tables::all();
    if let Some(name) = table {
        found.retain(|candidate| candidate.name == name);
        if found.is_empty() {
            return None;
        }
    }
    let narrowed: Vec<Table> = match (table, search) {
        (_, Some(text)) => {
            let needle = text.to_lowercase();
            found.into_iter().filter_map(|table| table.matching(&needle)).collect()
        }
        (Some(_), None) => found,
        (None, None) => found.into_iter().map(Table::into_header).collect(),
    };
    Some(narrowed.iter().map(|table| serde_json::json!(table)).collect())
}

impl Table {
    fn matching(self, needle: &str) -> Option<Self> {
        let columns: Vec<_> =
            self.columns.into_iter().filter(|column| mentions(needle, &[column.name, column.description])).collect();
        let signals: Vec<_> = self.signals.into_iter().filter_map(|signal| signal.matching(needle)).collect();
        let examples = self.examples.into_iter().filter(|sql| sql.to_lowercase().contains(needle)).collect();
        let itself = mentions(needle, &[self.name, self.description]);
        (itself || !columns.is_empty() || !signals.is_empty()).then_some(Self { columns, signals, examples, ..self })
    }
}

impl Signal {
    fn matching(self, needle: &str) -> Option<Self> {
        if mentions(needle, &[self.name, self.description.as_str()]) {
            return Some(self);
        }
        let attributes: Vec<_> = self
            .attributes
            .into_iter()
            .filter(|attribute| mentions(needle, &[attribute.name, attribute.description.as_str()]))
            .collect();
        (!attributes.is_empty()).then_some(Self { attributes, ..self })
    }
}

fn mentions(needle: &str, texts: &[&str]) -> bool {
    texts.iter().any(|text| text.to_lowercase().contains(needle))
}
