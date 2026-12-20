//! Turning conversation mode on commits with the event that records the rule, as `SessionChange::interaction` says.

use protocol::model::{ClientDevice, SessionId};
use rusqlite::params;

use super::super::{Reading, Store, StoreError};

impl Store {
    /// If conversation mode is on. The hub moves it only to another device.
    pub fn move_conversation(&self, id: &SessionId, device: &ClientDevice) -> Result<Reading, StoreError> {
        self.change_reading(
            id,
            "UPDATE sessions SET conversation = ?1 WHERE id = ?2 AND conversation IS NOT NULL",
            params![serde_json::to_string(device)?, id.as_str()],
        )
    }

    /// If it's on.
    pub fn end_conversation(&self, id: &SessionId) -> Result<Reading, StoreError> {
        self.change_reading(
            id,
            "UPDATE sessions SET conversation = NULL WHERE id = ?1 AND conversation IS NOT NULL",
            params![id.as_str()],
        )
    }
}
