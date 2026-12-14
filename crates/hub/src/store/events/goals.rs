//! A block stays beside its reply. The command that ended it can be many pages later.

use protocol::capability::turns::{GoalResolution, GoalTarget};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Seq, SessionId};
use rusqlite::{Connection, params};

use super::recording::{EventColumns, event_in};
use crate::store::{ByColumn, Columns, OneValue, Store, StoreError, lock, seq_column};

impl Store {
    /// Called before handing over a command. A resume can start another turn and block again on the same goal.
    pub(crate) fn blocked_goal(&self, id: &SessionId, target: &GoalTarget) -> Result<Option<(Seq, i64)>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {}, NULL FROM events WHERE session_id = ? AND kind = 'goal_blocked' ORDER BY seq DESC LIMIT 1",
            EventColumns::ROW
        ))?;
        let mut rows = statement.query([id.as_str()])?;
        let Some(row) = rows.next()? else { return Ok(None) };
        let event = event_in(id, row)?.0;
        let EventBody::GoalBlocked { goal, .. } = event.body else { return Ok(None) };
        if goal.target() != *target || resolution(&conn, id, event.seq, None)?.is_some() {
            return Ok(None);
        }
        Ok(Some((event.seq, event.ts_ms)))
    }
}

/// Fill only the copy sent with this page. The stored events remain immutable.
pub(super) fn show_resolutions(
    conn: &Connection,
    id: &SessionId,
    events: &mut [SessionEvent],
    through: Option<Seq>,
) -> Result<(), StoreError> {
    for event in events {
        if let EventBody::GoalBlocked { resolution: outcome, .. } = &mut event.body {
            *outcome = resolution(conn, id, event.seq, through)?;
        }
    }
    Ok(())
}

fn resolution(
    conn: &Connection,
    id: &SessionId,
    blocked: Seq,
    through: Option<Seq>,
) -> Result<Option<GoalResolution>, StoreError> {
    let mut statement = conn.prepare_cached(
        "SELECT body FROM events WHERE session_id = ?1 AND kind = 'goal_resolved'
         AND seq > ?2 AND seq <= ?3 AND json_extract(body, '$.blocked') = ?2 ORDER BY seq LIMIT 1",
    )?;
    let mut rows = statement.query(params![id.as_str(), seq_column(blocked), through.map_or(i64::MAX, seq_column)])?;
    let Some(row) = rows.next()? else { return Ok(None) };
    let encoded: String = row.at(OneValue)?;
    let EventBody::GoalResolved { resolution, .. } = serde_json::from_str(&encoded)? else { return Ok(None) };
    Ok(Some(resolution))
}
