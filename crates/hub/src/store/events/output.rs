//! The command's output field is either a string or a reference to the chunks for that block.
//! A reference can't decode as a protocol string, even if a reader bypasses the store.

use std::io;

use protocol::capability::calls::CallOutput;
pub(in crate::store) use protocol::client::reader::INLINE_COMMAND as INLINE;
use protocol::event::{ContentBlock, EventBody};
use protocol::model::{Seq, SessionId};
use rusqlite::types::Type;
use rusqlite::{Connection, Transaction, params};
use serde_json::{Value, json};

use crate::error::JsonProblem;
use crate::store::{At, ByColumn, Column, Columns, StoreError, columns, json_from, seq_column};

pub(super) const PREVIEW: usize = 96;
// SQLite can walk every overflow page before a requested offset within a single BLOB.
pub(super) const CHUNK: usize = 64 * 1024;

pub(in crate::store) struct Encoded {
    pub(in crate::store) body: String,
    /// Only split events need a separate size for the history limits.
    pub(in crate::store) original_bytes: Option<usize>,
    outputs: Vec<(usize, String)>,
}

impl Encoded {
    pub(in crate::store) fn new(event: &EventBody) -> Result<Self, StoreError> {
        if let EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } = event
            && blocks.iter().any(large_command)
        {
            let mut bytes = ByteCount(0);
            serde_json::to_writer(&mut bytes, event)?;
            if let Some(encoded) = Self::split(serde_json::to_value(event)?, bytes.0)? {
                return Ok(encoded);
            }
        }
        Ok(Self { body: serde_json::to_string(event)?, original_bytes: None, outputs: Vec::new() })
    }

    pub(in crate::store) fn split(mut body: Value, bytes: usize) -> Result<Option<Self>, StoreError> {
        let mut outputs = Vec::new();
        for (member, field) in commands(&mut body) {
            if field.as_str().is_some_and(|s| s.len() > INLINE)
                && let Value::String(text) = field.take()
            {
                *field = json!({"chunked_bytes": text.len(), "preview": &text[..text.floor_char_boundary(PREVIEW)]});
                outputs.push((member, text));
            }
        }
        if outputs.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self { body: serde_json::to_string(&body)?, original_bytes: Some(bytes), outputs }))
    }

    pub(in crate::store) fn write(self, tx: &Transaction<'_>, id: &SessionId, seq: Seq) -> Result<(), StoreError> {
        if self.outputs.is_empty() {
            return Ok(());
        }
        let mut insert = tx
            .prepare_cached("INSERT INTO command_output(session_id,result_seq,member,chunk,data) VALUES (?,?,?,?,?)")?;
        for (member, text) in self.outputs {
            for (chunk, data) in text.as_bytes().chunks(CHUNK).enumerate() {
                insert.execute(params![id.as_str(), seq_column(seq), member, chunk, data])?;
            }
        }
        Ok(())
    }
}

// Count escapes for the history budget without allocating another copy of the full output.
struct ByteCount(usize);

impl io::Write for ByteCount {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn large_command(block: &ContentBlock) -> bool {
    matches!(block, ContentBlock::CallResult { output: CallOutput::Command(c), .. } if c.output.len() > INLINE)
}

pub(super) fn commands(body: &mut Value) -> impl Iterator<Item = (usize, &mut Value)> {
    body.get_mut("blocks").and_then(Value::as_array_mut).into_iter().flatten().enumerate().filter_map(
        |(member, block)| {
            if block["type"] == "call_result" && block["output"]["kind"] == "command" {
                Some((member, block.get_mut("output")?.get_mut("output")?))
            } else {
                None
            }
        },
    )
}

pub(in crate::store) fn decode(
    conn: &Connection,
    id: &SessionId,
    seq: Seq,
    column: Column,
    body: &str,
    chunked: bool,
) -> rusqlite::Result<EventBody> {
    if !chunked {
        return json_from(column, body);
    }
    let mut value: Value = json_from(column, body)?;
    let mut restored = false;
    for (member, field) in commands(&mut value) {
        if let Some(bytes) = field["chunked_bytes"].as_u64() {
            *field = Value::String(read(conn, id, seq, member, bytes)?);
            restored = true;
        }
    }
    if !restored {
        return Err(column.unreadable(Type::Text, "missing command output reference".into()));
    }
    serde_json::from_value(value).map_err(|e| column.unreadable(Type::Text, Box::new(JsonProblem::from(e))))
}

columns! { struct Piece { chunk, data } }

fn read(conn: &Connection, id: &SessionId, seq: Seq, member: usize, bytes: u64) -> rusqlite::Result<String> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT {} FROM command_output WHERE session_id=? AND result_seq=? AND member=? ORDER BY chunk",
        Piece::LIST
    ))?;
    let mut rows = query.query(params![id.as_str(), seq_column(seq), member])?;
    let c = Piece::at(0);
    let mut output = Vec::new();
    let incomplete = || c.data.unreadable(Type::Blob, "incomplete command output".into());
    while let Some(row) = rows.next()? {
        let data = row.borrowed_at(c.data)?.as_blob().map_err(rusqlite::Error::from)?;
        let remaining = bytes.saturating_sub(output.len() as u64);
        if row.at::<usize>(c.chunk)? != output.len() / CHUNK
            || remaining == 0
            || data.len() as u64 != remaining.min(CHUNK as u64)
        {
            return Err(incomplete());
        }
        output.extend_from_slice(data);
    }
    if output.len() as u64 != bytes || bytes == 0 {
        return Err(incomplete());
    }
    String::from_utf8(output).map_err(|e| c.data.unreadable(Type::Blob, Box::new(e.utf8_error())))
}
