use std::collections::{BTreeMap, BTreeSet};

use hub_transcript::reader::{Input, Link, Preview, full_item, item};
use hub_transcript::{Role, placement};
use protocol::client::reader::{Delivery, Item, ItemId};
use protocol::event::{EventBody, EventClock, EventTiming};
use protocol::model::{AgentKind, InteractionMode, Place, RunId, Seq, SubagentId, TaskId};
use rusqlite::{Row, params};
use serde_json::Value;

use super::super::{links, output};
use super::index::{Entry, ReaderError, View};
use crate::store::{ByColumn, Columns, columns, maybe_text_at, place_of, seq_of};

pub(super) const STORED_LIMIT: usize = 4 * 1024 * 1024;
const MAX_LINKS: usize = 512;

#[derive(Default)]
pub(super) struct Batch {
    sources: BTreeMap<ItemId, Vec<Source>>,
    paired: BTreeMap<ItemId, ItemId>,
    events: BTreeMap<Seq, Saved>,
}

struct Source {
    id: ItemId,
    role: Role,
    delivery: Delivery,
    task: Option<TaskId>,
    child: Option<SubagentId>,
}

struct Saved {
    body: EventBody,
    previews: BTreeMap<u32, Preview>,
    place: Place,
    run: Option<RunId>,
    time: i64,
    agent: Option<AgentKind>,
    timing: Option<EventTiming>,
    interaction: InteractionMode,
}

columns! {struct Evidence {
    role="s.role",source_seq="s.source_seq",source_member="s.source_member",
    task="s.task",child="s.child",report="r.source_seq",report_member="r.source_member",settled="i.settled",taken="i.taken"
}}
columns! {struct Pair{seq,member,source_seq,source_member}}
columns! {struct Size{seq,bytes="octet_length(body)"}}
columns! {struct Event{
    seq,body,original_bytes,place,run,ts_ms,occurred_at_ms,worker_clock,replayed,interaction,
    agent="coalesce((SELECT json_extract(a.body,'$.from') FROM events a INDEXED BY events_by_kind
        WHERE a.session_id=e.session_id AND a.kind='agent_changed' AND a.seq>e.seq ORDER BY a.seq LIMIT 1),
        (SELECT agent FROM chat_execution WHERE chat_id=e.session_id))"
}}

impl Batch {
    // Keep a prefix of whole items. A shared event counts once, even when several blocks need it.
    pub(super) fn load(&mut self, view: &View<'_>, keys: &mut Vec<Entry>, bytes: usize) -> Result<(), ReaderError> {
        if keys.is_empty() {
            return Ok(());
        }
        self.links(view, keys)?;
        let ids: Vec<_> = keys.iter().map(|k| (k.order.id.seq.get(), k.order.id.member)).collect();
        self.pairs(view, &serde_json::to_string(&ids)?)?;
        let mut ids = BTreeSet::new();
        for entry in keys.iter() {
            ids.extend(self.sequences(entry.order.id));
        }
        let chat = view.document.chat.as_str();
        let sql =
            format!("SELECT {} FROM json_each(?1) k CROSS JOIN events WHERE session_id=?2 AND seq=k.value", Size::LIST);
        let mut stmt = view.db.prepare_cached(&sql)?;
        let c = Size::at(0);
        let sizes = stmt
            .query_map(params![serde_json::to_string(&ids)?, chat], |row| {
                Ok((seq_of(row, c.seq)?, row.at::<usize>(c.bytes)?))
            })?
            .collect::<rusqlite::Result<BTreeMap<_, _>>>()?;
        let mut remaining = STORED_LIMIT.min(bytes);
        ids.clear();
        for (i, key) in keys.iter().enumerate() {
            let added: BTreeSet<_> = self.sequences(key.order.id).filter(|s| !ids.contains(s)).collect();
            let bytes = added.iter().try_fold(0usize, |total, seq| {
                let size = *sizes.get(seq).ok_or(ReaderError::Incomplete)?;
                total.checked_add(size).ok_or(ReaderError::Limit)
            })?;
            // A large first item must let the scan advance. Bound that decode by the event frame limit.
            let limit = if i == 0 { protocol::frame::MAX_FRAME_BYTES } else { remaining };
            if bytes > limit {
                keys.truncate(i);
                break;
            }
            remaining = remaining.saturating_sub(bytes);
            ids.extend(added);
        }
        if keys.is_empty() {
            return Err(ReaderError::Limit);
        }
        self.fetch(view, &ids)
    }

    fn sequences(&self, id: ItemId) -> impl Iterator<Item = Seq> {
        std::iter::once(id.seq).chain(self.sources.get(&id).into_iter().flatten().map(|s| s.id.seq))
    }

    fn links(&mut self, view: &View<'_>, keys: &mut Vec<Entry>) -> Result<(), ReaderError> {
        // Seek in request order. Sorting a join by the key index would visit every link before applying the limit.
        let sql = format!(
            "SELECT {} FROM transcript_sources s INDEXED BY sources_of_item
             LEFT JOIN transcript_sources r INDEXED BY sources_of_item ON r.session_id=s.session_id AND r.seq=s.source_seq
                 AND r.member=s.source_member AND r.role=?4
             LEFT JOIN transcript_items i ON i.doc=?5 AND i.seq=s.source_seq AND i.member=s.source_member AND s.role=?6
             WHERE s.session_id=?1 AND s.seq=?2 AND s.member=?3 LIMIT ?7",
            Evidence::LIST
        );
        let mut stmt = view.db.prepare_cached(&sql)?;
        let c = Evidence::at(0);
        let mut remaining = MAX_LINKS;
        for (index, key) in keys.iter().enumerate() {
            let owner = key.order.id;
            let mut rows = stmt.query(params![
                view.document.chat.as_str(),
                owner.seq.get(),
                owner.member,
                links::name(Role::Report),
                view.doc,
                links::name(Role::Answer),
                remaining + 1
            ])?;
            let mut list = Vec::new();
            while let Some(row) = rows.next()? {
                if remaining == 0 {
                    keys.truncate(index);
                    return Ok(());
                }
                remaining -= 1;
                list.push(Source::read(row, c, view.newest)?);
                if let Some(seq) = row.at::<Option<u64>>(c.report)? {
                    let id = ItemId { seq: Seq::new(seq), member: row.at(c.report_member)? };
                    list.push(Source {
                        id,
                        role: Role::Report,
                        delivery: Delivery::Unreported,
                        child: None,
                        task: None,
                    });
                }
            }
            if list.is_empty() {
                continue;
            }
            list.sort_by_key(|s| s.id);
            // A dropped answer can be replaced. Only the latest one controls the question.
            if let Some(last) = list.iter().rev().find(|s| s.role == Role::Answer).map(|s| s.id) {
                list.retain(|s| s.role != Role::Answer || s.id == last);
            }
            self.sources.insert(owner, list);
        }
        Ok(())
    }

    fn pairs(&mut self, view: &View<'_>, json: &str) -> Result<(), ReaderError> {
        let sql = format!(
            "SELECT {} FROM json_each(?1) k CROSS JOIN transcript_sources
            WHERE session_id=?2 AND source_seq=k.value->>0 AND source_member=k.value->>1 AND role=?3",
            Pair::LIST
        );
        let mut stmt = view.db.prepare_cached(&sql)?;
        let mut rows = stmt.query(params![json, view.document.chat.as_str(), links::name(Role::Result)])?;
        let c = Pair::at(0);
        while let Some(row) = rows.next()? {
            let result = ItemId { seq: seq_of(row, c.source_seq)?, member: row.at(c.source_member)? };
            self.paired.insert(result, ItemId { seq: seq_of(row, c.seq)?, member: row.at(c.member)? });
        }
        Ok(())
    }

    fn fetch(&mut self, view: &View<'_>, ids: &BTreeSet<Seq>) -> Result<(), ReaderError> {
        let sql = format!(
            "SELECT {} FROM json_each(?1) k CROSS JOIN events e WHERE session_id=?2 AND seq=k.value",
            Event::LIST
        );
        let mut stmt = view.db.prepare_cached(&sql)?;
        let mut rows = stmt.query(params![serde_json::to_string(ids)?, view.document.chat.as_str()])?;
        let c = Event::at(0);
        while let Some(row) = rows.next()? {
            let json: String = row.at(c.body)?;
            let (body, previews) = decode(&json, row.at::<Option<usize>>(c.original_bytes)?.is_some())?;
            let timing = if let Some(occurred_at_ms) = row.at(c.occurred_at_ms)? {
                let clock = if row.at(c.worker_clock)? { EventClock::Worker } else { EventClock::Hub };
                Some(EventTiming { occurred_at_ms, clock, replayed: row.at(c.replayed)? })
            } else {
                None
            };
            self.events.insert(
                seq_of(row, c.seq)?,
                Saved {
                    body,
                    previews,
                    timing,
                    interaction: maybe_text_at(row, c.interaction)?.unwrap_or(InteractionMode::Typing),
                    run: row.at::<Option<i64>>(c.run)?.map(|run| RunId::new(run.cast_unsigned())),
                    agent: row
                        .at::<Option<String>>(c.agent)?
                        .map(|s| AgentKind::parse(&s).unwrap_or(AgentKind::Unknown)),
                    time: row.at(c.ts_ms)?,
                    place: place_of(row, c.place)?,
                },
            );
        }
        Ok(())
    }

    pub(super) fn assemble(&self, view: &View<'_>, entry: Entry, full: bool) -> Result<Item, ReaderError> {
        let id = entry.order.id;
        let event = self.events.get(&id.seq).ok_or(ReaderError::Incomplete)?;
        let input = Input {
            event: &event.body,
            timing: event.timing,
            interaction: event.interaction,
            run: event.run,
            recorded_at_ms: event.time,
            agent: event.agent,
            order: entry.order,
            place: event.place,
            delivery: if matches!(event.body, EventBody::UserPrompt { .. }) {
                placement::delivery(id.seq, entry.settled, view.newest)
            } else {
                Delivery::Unreported
            },
            preview: event.previews.get(&id.member).cloned(),
            paired: self.paired.get(&id).copied(),
        };
        let mut links = Vec::new();
        for source in self.sources.get(&id).into_iter().flatten() {
            let saved = self.events.get(&source.id.seq).ok_or(ReaderError::Incomplete)?;
            links.push(Link {
                delivery: source.delivery,
                role: source.role,
                source: source.id,
                event: &saved.body,
                preview: saved.previews.get(&source.id.member).cloned(),
                task: source.task.as_ref(),
                child: source.child.as_ref(),
            });
        }
        if full { full_item(input, &links) } else { item(input, &links) }.ok_or(ReaderError::Incomplete)
    }
}

impl Source {
    fn read(row: &Row<'_>, c: Evidence, newest: Option<Seq>) -> Result<Self, ReaderError> {
        let id = ItemId { seq: seq_of(row, c.source_seq)?, member: row.at(c.source_member)? };
        let role = links::role(&row.at::<String>(c.role)?).ok_or(ReaderError::Incomplete)?;
        let delivery = if role == Role::Answer {
            let settled = row.at::<Option<u64>>(c.settled)?.map(Seq::new).zip(row.at(c.taken)?);
            placement::delivery(id.seq, settled, newest)
        } else {
            Delivery::Unreported
        };
        Ok(Self {
            id,
            role,
            delivery,
            task: row.at::<Option<String>>(c.task)?.map(Into::into),
            child: row.at::<Option<String>>(c.child)?.map(Into::into),
        })
    }
}

fn decode(json: &str, split: bool) -> Result<(EventBody, BTreeMap<u32, Preview>), ReaderError> {
    let mut previews = BTreeMap::new();
    if !split {
        return Ok((serde_json::from_str(json)?, previews));
    }
    let mut value: Value = serde_json::from_str(json)?;
    for (member, field) in output::commands(&mut value) {
        if field.is_string() {
            continue;
        }
        let bytes =
            field["chunked_bytes"].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or(ReaderError::Incomplete)?;
        let preview = field["preview"].as_str().ok_or(ReaderError::Incomplete)?;
        if bytes <= output::INLINE || preview.len() > output::PREVIEW {
            return Err(ReaderError::Incomplete);
        }
        previews.insert(
            u32::try_from(member).map_err(|_| ReaderError::Incomplete)?,
            Preview { bytes, preview: preview.to_owned() },
        );
        *field = Value::String(String::new());
    }
    if previews.is_empty() {
        return Err(ReaderError::Incomplete);
    }
    Ok((serde_json::from_value(value)?, previews))
}
