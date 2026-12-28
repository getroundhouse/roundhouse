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

/// The column held whether the prompt was taken before one could be unconfirmed.
fn settlement_column(how: Settlement) -> Option<i64> {
    match how {
        Settlement::Dropped => Some(0),
        Settlement::Taken => Some(1),
        Settlement::Unconfirmed { withdrawn: false } => Some(2),
        Settlement::Unconfirmed { withdrawn: true } => Some(3),
        Settlement::Unknown => None,
    }
}

pub(in crate::store) fn settled(at: Option<u64>, how: Option<i64>) -> Option<(Seq, Settlement)> {
    let how = match how? {
        0 => Settlement::Dropped,
        1 => Settlement::Taken,
        2 => Settlement::Unconfirmed { withdrawn: false },
        3 => Settlement::Unconfirmed { withdrawn: true },
        _ => Settlement::Unknown,
    };
    Some((Seq::new(at?), how))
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
        Some(Fact::Settled(target, how)) => settle(db, doc, seq, place, target, how)?,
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
    // One nobody answered for stays where it was recorded.
    let moves = !matches!(how, Settlement::Unconfirmed { .. });
    let changed = db
        .prepare_cached(
            "UPDATE transcript_items SET position=coalesce(asked,iif(?,?,prompt_place)),settled=?,taken=?
             WHERE doc=? AND seq=? AND member=0 AND prompt_place IS NOT NULL",
        )?
        .execute(params![moves, place.get(), seq.get(), settlement_column(how), doc, target.get()])?;
    if changed > 0 {
        db.prepare_cached("UPDATE transcript_documents SET edited=? WHERE doc=?")?.execute(params![seq.get(), doc])?;
    }
    Ok(())
}
