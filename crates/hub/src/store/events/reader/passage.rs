use std::num::NonZeroU32;
use std::ops::Range;

use protocol::client::reader::{Field, ItemId, Part, PartRead, Span};
use protocol::client::window::Filter;
use rusqlite::{Connection, params};

use super::super::output::CHUNK;
use super::batch::{Batch, STORED_LIMIT};
use super::index::{ReaderError, View};
use super::scan::FindView;
use crate::store::{ByColumn, OneValue, Store};

const MAX_RANGE: usize = 1024 * 1024;

impl Store {
    /// Expand a cut through a code point to include that character. Charge the actual reply.
    pub(crate) fn read_part(&self, part: &Part, range: Span, bytes: NonZeroU32) -> Result<PartRead, ReaderError> {
        let result = Self::slice(&mut self.reader.lock(), part, range, bytes.get() as usize);
        match result {
            Ok((start, text, total_bytes)) => {
                let value =
                    PartRead::Slice { part: part.clone(), start: start as u64, text, total_bytes: total_bytes as u64 };
                if rrpc::encode(&value).map_err(|_| ReaderError::Incomplete)?.len() > bytes.get() as usize {
                    return Ok(PartRead::LimitTooSmall);
                }
                Ok(value)
            }
            Err(ReaderError::Missing) => Ok(PartRead::Missing),
            Err(ReaderError::Changed) => Ok(PartRead::Changed),
            Err(ReaderError::Limit) => Ok(PartRead::LimitTooSmall),
            Err(error) => Err(error),
        }
    }

    fn slice(
        conn: &mut Connection,
        part: &Part,
        span: Span,
        bytes: usize,
    ) -> Result<(usize, String, usize), ReaderError> {
        if span.start >= span.end {
            return Err(ReaderError::Invalid);
        }
        if span.end - span.start > MAX_RANGE.min(bytes) as u64 {
            return Err(ReaderError::Limit);
        }
        let offset = |n| usize::try_from(n).map_err(|_| ReaderError::Invalid);
        let range = offset(span.start)?..offset(span.end)?;
        let tx = conn.transaction()?;
        let view = View::open(&tx, &part.document, Filter::Diagnostics)?;
        let key = view.get(part.item)?;
        let mut batch = Batch::default();
        batch.load(&view, &mut vec![key], STORED_LIMIT)?;
        let item = batch.assemble(&view, key, true)?;
        if item.version(part.field).ok_or(ReaderError::Missing)? != part.version {
            return Err(ReaderError::Changed);
        }
        if let Some(p) = item.partials.iter().find(|p| p.field == Field::Output && part.field == p.field) {
            let source = item.reply.as_ref().map_or(part.item, |reply| reply.source);
            if source.seq != p.version {
                return Err(ReaderError::Incomplete);
            }
            return chunks(&view, source, offset(p.bytes)?, range);
        }
        inline(item.text(part.field).ok_or(ReaderError::Missing)?, range)
    }
}

impl FindView<'_> {
    /// The item and the output length came from this same snapshot.
    pub(crate) fn output(&self, source: ItemId, bytes: u64, range: Span) -> Result<String, ReaderError> {
        let offset = |n| usize::try_from(n).map_err(|_| ReaderError::Invalid);
        let span = offset(range.start)?..offset(range.end)?;
        if span.is_empty() || span.len() > MAX_RANGE {
            return Err(ReaderError::Invalid);
        }
        let (start, mut text, _) = chunks(&self.0, source, offset(bytes)?, span.clone())?;
        if start != span.start {
            return Err(ReaderError::Invalid);
        }
        text.truncate(text.floor_char_boundary(span.len()));
        Ok(text)
    }
}

fn inline(text: &str, range: Range<usize>) -> Result<(usize, String, usize), ReaderError> {
    if range.end > text.len() {
        return Err(ReaderError::Invalid);
    }
    let start = text.floor_char_boundary(range.start);
    let end = text.ceil_char_boundary(range.end);
    if end - start > MAX_RANGE {
        return Err(ReaderError::Limit);
    }
    Ok((start, text[start..end].to_owned(), text.len()))
}

fn chunks(
    view: &View<'_>,
    source: ItemId,
    total: usize,
    range: Range<usize>,
) -> Result<(usize, String, usize), ReaderError> {
    if range.end > total {
        return Err(ReaderError::Invalid);
    }
    // A UTF-8 scalar can extend at most three bytes beyond either edge, even across chunks.
    let left = range.start.saturating_sub(3);
    let right = range.end.saturating_add(3).min(total);
    let mut bytes = Vec::with_capacity(right - left);
    let mut query = view.db.prepare_cached(
        "SELECT substr(data,?5,?6) FROM command_output
        WHERE session_id=?1 AND result_seq=?2 AND member=?3 AND chunk=?4 AND length(data)=?7",
    )?;
    for chunk in left / CHUNK..=(right - 1) / CHUNK {
        let base = chunk * CHUNK;
        let offset = left.saturating_sub(base);
        let count = (right - base).min(CHUNK) - offset;
        let mut rows = query.query(params![
            view.document.chat.as_str(),
            source.seq.get(),
            source.member,
            chunk,
            offset + 1,
            count,
            (total - base).min(CHUNK)
        ])?;
        let piece = rows.next()?.ok_or(ReaderError::Incomplete)?.at::<Vec<u8>>(OneValue)?;
        if piece.len() != count {
            return Err(ReaderError::Incomplete);
        }
        bytes.extend(piece);
    }
    let mut start = range.start - left;
    let mut end = range.end - left;
    while start > 0 && bytes[start] & 0xc0 == 0x80 {
        start -= 1;
    }
    while end < bytes.len() && bytes[end] & 0xc0 == 0x80 {
        end += 1;
    }
    if end - start > MAX_RANGE {
        return Err(ReaderError::Limit);
    }
    let text = std::str::from_utf8(&bytes[start..end]).map_err(|_| ReaderError::Incomplete)?;
    Ok((left + start, text.to_owned(), total))
}
