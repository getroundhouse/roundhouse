use protocol::client::log;
use protocol::event::SessionEvent;
use protocol::model::{Place, SessionId, SubagentId};

use super::{Connection, Result};

impl Connection {
    /// The agent's own events, or `subagent`'s, from `from_place` on, and the place of the newest of them.
    pub fn session_read_places(
        &self,
        id: &SessionId,
        subagent: Option<&SubagentId>,
        from_place: Place,
        limit: u32,
    ) -> Result<(Vec<SessionEvent>, Place)> {
        let read = log::SessionReadPlaces {
            id: id.clone(),
            subagent: subagent.cloned(),
            from_place,
            limit,
            max_bytes: None,
            include_raw: false,
        };
        let log::PlacedEvents { events, last_place } = self.call(read)?;
        Ok((events, last_place))
    }
}
