use rusqlite::{Transaction, params};
use serde_json::Value;

use crate::store::{ByColumn, Columns, StoreError, columns};

columns! {
    struct WatchColumns { id, watch }
}

/// An older build's rows lack most of a pull request's summary, so each keeps none: the hub's next read of an open wait
/// finds them again, and an ended one's ending says what ended it.
pub(super) fn pull_requests_as_facets(tx: &Transaction<'_>) -> Result<(), StoreError> {
    let c = WatchColumns::at(0);
    let rows = tx
        .prepare(&format!("SELECT {} FROM waits WHERE watch IS NOT NULL", WatchColumns::LIST))?
        .query_map([], |row| Ok((row.at::<String>(c.id)?, row.at::<String>(c.watch)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut write = tx.prepare("UPDATE waits SET watch = ?2 WHERE id = ?1")?;
    // What isn't a watch is left as it was, rather than taken for a wait with none, which is one on the workspace's
    // pull request.
    let rows = rows.into_iter().filter_map(|(id, watch)| Some((id, without_pull_requests(&watch)?)));
    for (id, watch) in rows {
        write.execute(params![id, watch])?;
    }
    Ok(())
}

/// `None` for what isn't a watch.
fn without_pull_requests(watch: &str) -> Option<String> {
    let mut watch: Value = serde_json::from_str(watch).ok()?;
    *watch.pointer_mut("/snapshot/pull_requests")? = Value::Array(Vec::new());
    Some(watch.to_string())
}

/// Nothing is carried: an open wait's next read finds its pull requests again, and until then it watches those it was
/// asked for. An ended wait's is left, as it ended. The trigger goes, since nothing it shows changes there now.
pub(super) fn reads_observed(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch("DROP TRIGGER waits_move_session_on_observation;")?;
    let c = WatchColumns::at(0);
    let rows = tx
        .prepare(&format!("SELECT {} FROM waits WHERE watch IS NOT NULL AND ended_at_ms IS NULL", WatchColumns::LIST))?
        .query_map([], |row| Ok((row.at::<String>(c.id)?, row.at::<String>(c.watch)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut write = tx.prepare("UPDATE waits SET watch = ?2 WHERE id = ?1")?;
    let rows = rows.into_iter().filter_map(|(id, watch)| Some((id, without_read(&watch)?)));
    for (id, watch) in rows {
        write.execute(params![id, watch])?;
    }
    Ok(())
}

/// No pull requests, no failure and nothing it ended on. `None` for what isn't a watch.
fn without_read(watch: &str) -> Option<String> {
    let mut watch: Value = serde_json::from_str(watch).ok()?;
    *watch.pointer_mut("/snapshot/pull_requests")? = Value::Array(Vec::new());
    let fields = watch.as_object_mut()?;
    fields.insert("read_error".into(), Value::Null);
    fields.insert("affected".into(), Value::Array(Vec::new()));
    Some(watch.to_string())
}

/// Nothing has read or written them since the tool that waited on one pull request went, before the floor.
pub(super) const SEEN_DROPPED: &str = r"
    ALTER TABLE waits DROP COLUMN seen_left_queue_at_ms;
    ALTER TABLE waits DROP COLUMN seen_changes_requested_at_ms;
";

/// Calls off every open wait with no watch, since nothing judges one. That tool went before the floor, but the two
/// builds before it left a database at the floor's schema with such waits in it. An agent's CLI asking after one
/// hears it was called off.
pub(super) const UNWATCHED_CALLED_OFF: &str = r"
    UPDATE waits
        SET ended_at_ms = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER), ended = 'cancelled'
        WHERE watch IS NULL AND ended_at_ms IS NULL;
";
