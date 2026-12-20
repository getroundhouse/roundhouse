use protocol::worker::reads::TARGET_ANSWER_BYTES;
use serde_json::{Value, json};

use super::values::size;

/// Each group comes with the continuation for a page ending there. Reserve it before accepting the
/// group, and always take the first group so a caller can advance past oversized metadata.
pub(super) fn page<G: IntoIterator<Item = Value>>(
    mut header: Value,
    field: impl Fn(&mut Value) -> &mut Value,
    groups: impl IntoIterator<Item = (G, Option<Value>)>,
) -> Value {
    *field(&mut header) = json!([]);
    let mut bytes = size(&header);
    let mut rows = Vec::new();
    let mut next = None;
    for (group, continuation) in groups {
        let start = rows.len();
        for row in group {
            bytes += size(&row) + usize::from(!rows.is_empty());
            rows.push(row);
        }
        // Merging the continuation replaces its braces with one comma.
        let extra = continuation.as_ref().map_or(0, |c| size(c) - 1);
        if start > 0 && bytes + extra > TARGET_ANSWER_BYTES {
            rows.truncate(start);
            break;
        }
        next = continuation;
        if bytes >= TARGET_ANSWER_BYTES {
            break;
        }
    }
    *field(&mut header) = Value::Array(rows);
    if let (Some(fields), Some(Value::Object(extra))) = (header.as_object_mut(), next) {
        fields.extend(extra);
    }
    header
}
