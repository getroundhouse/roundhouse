use protocol::event::EventBody;
use protocol::find::{Found, Needle};
use protocol::model::{Place, SessionId, SubagentId};

use super::super::{ByColumn, Columns, Store, StoreError, columns, lock, place_of};

impl Store {
    /// Oldest first, as [`Needle::is_in_event`] says, in one statement, so it's as of one moment. A body is parsed only
    /// when its text may hold the needle, so a long chat costs about two reads of its text. On a separate connection,
    /// so other reads don't wait for it.
    pub fn find_events(
        &self,
        session_id: &SessionId,
        subagent: Option<&SubagentId>,
        needle: &Needle,
    ) -> Result<Found, StoreError> {
        let finder = lock(&self.finder);
        let conn = &finder.conn;
        columns! {
            struct FindColumns { place, body }
        }
        let c = FindColumns::at(0);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM events WHERE session_id = ? AND subagent IS ? ORDER BY place",
            FindColumns::LIST
        ))?;
        let mut rows = statement.query(rusqlite::params![session_id.as_str(), subagent.map(SubagentId::as_str)])?;
        let mut found = Found { places: Vec::new(), through: Place::default() };
        while let Some(row) = rows.next()? {
            let place = place_of(row, c.place)?;
            found.through = place;
            // Borrowed rather than copied, since most bodies are passed over.
            let body = row.borrowed_at(c.body)?.as_str().map_err(rusqlite::Error::from)?;
            if needle.may_be_in_json(body) && needle.is_in_event(&serde_json::from_str::<EventBody>(body)?) {
                found.places.push(place);
            }
        }
        Ok(found)
    }
}
