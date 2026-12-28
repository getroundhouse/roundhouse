use hub_transcript::placement::Fact;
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
            // An answer stays with its question even while it waits. Any other prompt waits after every recorded place.
            position = asked;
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

fn settle(db: &Connection, doc: i64, seq: Seq, place: Place, target: Seq, how: Settlement) -> rusqlite::Result<()> {
    if target >= seq {
        return Ok(());
    }
    let settled = db
        .prepare_cached(
            "UPDATE transcript_items SET position=coalesce(asked,?),settled=?,taken=?
             WHERE doc=? AND seq=? AND member=0 AND prompt_place IS NOT NULL",
        )?
        .execute(params![place.get(), seq.get(), how == Settlement::Taken, doc, target.get()])?;
    if settled > 0 {
        db.prepare_cached("UPDATE transcript_documents SET edited=? WHERE doc=?")?.execute(params![seq.get(), doc])?;
    }
    Ok(())
}
