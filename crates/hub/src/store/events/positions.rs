use hub_transcript::placement::{Fact, Reclassify, reclassify};
use protocol::event::EventBody;
use protocol::model::{Place, Seq, SessionId, Settlement, SubagentId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::store::StoreError;

pub(super) fn index(
    db: &Connection,
    id: &SessionId,
    seq: Seq,
    place: Place,
    subagent: Option<&SubagentId>,
    body: &EventBody,
) -> Result<(), StoreError> {
    super::links::record(db, id, seq, subagent, body)?;
    let doc = document(db, id.as_str(), subagent.map(SubagentId::as_str))?;
    write(db, doc, seq, place, body)?;
    Ok(())
}

fn document(db: &Connection, id: &str, child: Option<&str>) -> rusqlite::Result<i64> {
    let key = params![id, child];
    if let Some(doc) = db
        .prepare_cached("SELECT doc FROM transcript_documents WHERE session_id=? AND child IS ?")?
        .query_row(key, crate::store::OneValue::read)
        .optional()?
    {
        return Ok(doc);
    }
    db.prepare_cached("INSERT INTO transcript_documents(session_id,child) VALUES(?,?)")?.insert(key)
}

fn write(db: &Connection, doc: i64, seq: Seq, place: Place, body: &EventBody) -> rusqlite::Result<()> {
    let mut position = Some(place);
    let mut prompt_place = None;
    let mut asked = None;
    match Fact::of(body) {
        Some(Fact::Prompt(question)) => {
            prompt_place = Some(place);
            asked = question;
            position = hub_transcript::placement::position(place, asked, newest(db, doc)?);
            if asked.is_some() {
                db.prepare_cached("UPDATE transcript_documents SET edited=? WHERE doc=?")?
                    .execute(params![seq.get(), doc])?;
            }
        }
        Some(Fact::Taken(target)) => settle(db, doc, seq, place, target, Settlement::Taken)?,
        Some(Fact::Dropped(target)) => settle(db, doc, seq, place, target, Settlement::Dropped)?,
        None => {}
    }

    // Moving a prompt still leaves its delivery event at its own place in the history.
    let mut insert = db.prepare_cached(
        "INSERT INTO transcript_items(doc,seq,member,position,context_only,prompt_place,asked) VALUES(?,?,?,?,?,?,?)",
    )?;
    let context = hub_transcript::reader::context_only(body);
    let position = position.map_or(i64::MAX, crate::store::place_column);
    for member in 0..hub_transcript::reader::member_count(body) {
        insert.execute(params![
            doc,
            seq.get(),
            member,
            position,
            context,
            prompt_place.map(Place::get),
            asked.map(Place::get)
        ])?;
    }
    Ok(())
}

fn newest(db: &Connection, doc: i64) -> rusqlite::Result<Option<Seq>> {
    let seq = db
        .prepare_cached("SELECT newest FROM transcript_documents WHERE doc=?")?
        .query_row([doc], crate::store::OneValue::read::<Option<u64>>)?;
    Ok(seq.map(Seq::new))
}

fn settle(db: &Connection, doc: i64, seq: Seq, place: Place, target: Seq, how: Settlement) -> rusqlite::Result<()> {
    if target >= seq {
        return Ok(());
    }
    let changed = db
        .prepare_cached(
            "UPDATE transcript_items SET position=coalesce(asked,?),settled=?,taken=?
             WHERE doc=? AND seq=? AND member=0 AND prompt_place IS NOT NULL",
        )?
        .execute(params![place.get(), seq.get(), how == Settlement::Taken, doc, target.get()])?;
    if changed == 0 {
        return Ok(());
    }
    let newest = newest(db, doc)?;
    match reclassify(newest, target) {
        Reclassify::WaitAfter(start) => {
            db.prepare_cached(
                "UPDATE transcript_items INDEXED BY movable_prompts SET position=? WHERE doc=? AND seq>?
                 AND prompt_place IS NOT NULL AND asked IS NULL",
            )?
            .execute(params![i64::MAX, doc, start.get()])?;
        }
        Reclassify::RestoreBetween(start, end) => {
            db.prepare_cached(
                "UPDATE transcript_items INDEXED BY movable_prompts SET position=prompt_place WHERE doc=? AND seq>? AND seq<?
                 AND prompt_place IS NOT NULL AND asked IS NULL",
            )?
            .execute(params![doc, start.get(), end.get()])?;
        }
        Reclassify::None => {}
    }
    let high = newest.map_or(target, |old| old.max(target));
    db.prepare_cached("UPDATE transcript_documents SET newest=?,edited=? WHERE doc=?")?.execute(params![
        high.get(),
        seq.get(),
        doc
    ])?;
    Ok(())
}
