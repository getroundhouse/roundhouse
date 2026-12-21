use std::collections::VecDeque;
use std::time::Duration;

use protocol::model::SessionId;
use protocol::worker::reads::TARGET_ANSWER_BYTES;
use serde_json::{Value, json};
use tokio::time::Instant;
use uuid::Uuid;

use super::read::{MAX_BYTES, MAX_ROWS, QueryError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadKind {
    Schema,
    Query,
}

impl ReadKind {
    fn field(self) -> &'static str {
        match self {
            Self::Schema => "tables",
            Self::Query => "rows",
        }
    }
}

// Keep the encoded rows, rather than 100,000 trees of JSON values. Only
// materialize the requested page. Page boundaries are fixed before publication.
pub(super) struct Pages {
    kind: ReadKind,
    pub(super) header: Value,
    body: Vec<Vec<u8>>,
    capacity: usize,
    bytes: usize,
    pub(super) count: usize,
}

impl Pages {
    pub(super) fn new(kind: ReadKind, mut header: Value) -> Result<Self, QueryError> {
        header[kind.field()] = json!([]);
        let bytes = header.to_string().len();
        // At most one page per row, including the longest possible cursor.
        let reserve = format!(r#","next_cursor":"{}-{MAX_ROWS}""#, Uuid::nil()).len();
        let capacity = TARGET_ANSWER_BYTES.checked_sub(bytes + reserve).ok_or(QueryError::RowTooLarge)?;
        Ok(Self { kind, header, body: vec![vec![]], capacity, bytes, count: 0 })
    }

    pub(super) fn push(&mut self, item: &Value) -> Result<(), QueryError> {
        let encoded = serde_json::to_vec(item).map_err(|_| QueryError::UnsupportedType)?;
        if encoded.len() > self.capacity {
            return Err(QueryError::RowTooLarge);
        }
        self.bytes += encoded.len() + usize::from(self.count > 0);
        self.count += 1;
        if self.bytes > MAX_BYTES || self.count > MAX_ROWS {
            return Err(QueryError::TooLarge);
        }
        let page = self.body.last_mut().ok_or(QueryError::Unavailable)?;
        if !page.is_empty() && page.len() + 1 + encoded.len() > self.capacity {
            self.body.push(encoded);
        } else {
            if !page.is_empty() {
                page.push(b',');
            }
            page.extend(encoded);
        }
        Ok(())
    }

    // Repeat the table description when its signals span several pages.
    // Keep an attribute with the definition that gives it meaning.
    pub(super) fn table(&mut self, mut table: Value) -> Result<(), QueryError> {
        if table.to_string().len() <= self.capacity {
            return self.push(&table);
        }
        let fields = table.as_object_mut().ok_or(QueryError::Unavailable)?;
        let mut pieces = Vec::new();
        for key in ["columns", "joins", "examples", "signals"] {
            if let Some(Value::Array(values)) = fields.remove(key) {
                pieces.extend(values.into_iter().map(|v| (key, v)));
            }
        }
        let base = table.to_string().len();
        let mut group = table.clone();
        let mut bytes = base;
        for (key, value) in pieces {
            let size = value.to_string().len();
            let field = key.len() + 6; // ,"key":[]
            let overhead = if group.get(key).is_some() { 1 } else { field };
            if bytes + overhead + size > self.capacity {
                if base + field + size > self.capacity {
                    return Err(QueryError::RowTooLarge);
                }
                self.push(&group)?;
                group = table.clone();
                bytes = base;
            }
            if let Some(list) = group[key].as_array_mut() {
                list.push(value);
                bytes += 1 + size;
            } else {
                group[key] = Value::Array(vec![value]);
                bytes += field + size;
            }
        }
        self.push(&group)
    }

    fn page(&self, id: Uuid, index: usize) -> Result<Value, QueryError> {
        let items = self.body.get(index).ok_or(QueryError::Expired)?;
        let mut page = self.header.clone();
        let bytes = [b"[", items.as_slice(), b"]"].concat();
        page[self.kind.field()] = serde_json::from_slice(&bytes).map_err(|_| QueryError::Unavailable)?;
        if index + 1 < self.body.len() {
            page["next_cursor"] = json!(format!("{id}-{}", index + 1));
        }
        Ok(page)
    }
}

struct Saved {
    id: Uuid,
    caller: SessionId,
    used: Instant,
    result: Pages,
}

#[derive(Default)]
pub(crate) struct Cache(VecDeque<Saved>);

impl Cache {
    // Allow two full results or several smaller ones without keeping an
    // unbounded number of abandoned searches.
    const IDLE: Duration = Duration::from_secs(300);

    fn expire(&mut self) {
        while self.0.front().is_some_and(|s| s.used.elapsed() >= Self::IDLE) {
            self.0.pop_front();
        }
    }

    pub(super) fn start(&mut self, caller: &SessionId, result: Pages) -> Result<Value, QueryError> {
        let id = Uuid::new_v4();
        let first = result.page(id, 0)?;
        self.expire();
        if result.body.len() > 1 {
            while self.0.len() >= 64
                || self.0.iter().map(|s| s.result.bytes).sum::<usize>() + result.bytes > 2 * MAX_BYTES
            {
                self.0.pop_front();
            }
            self.0.push_back(Saved { id, caller: caller.clone(), used: Instant::now(), result });
        }
        Ok(first)
    }

    pub(super) fn more(&mut self, caller: &SessionId, kind: ReadKind, cursor: &str) -> Result<Value, QueryError> {
        self.expire();
        let (id, index) = cursor.rsplit_once('-').ok_or(QueryError::Expired)?;
        let id = Uuid::parse_str(id).map_err(|_| QueryError::Expired)?;
        let index = index.parse().map_err(|_| QueryError::Expired)?;
        let position = self
            .0
            .iter()
            .position(|s| s.id == id && &s.caller == caller && s.result.kind == kind)
            .ok_or(QueryError::Expired)?;
        let page = self.0[position].result.page(id, index)?;
        if let Some(mut saved) = self.0.remove(position) {
            saved.used = Instant::now();
            self.0.push_back(saved);
        }
        Ok(page)
    }
}
