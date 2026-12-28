use protocol::model::SessionId;
use protocol::worker::sessions::Execution;

use super::super::{Store, StoreError};

impl Store {
    /// The last its worker reported.
    pub fn recorded_execution(&self, session: &SessionId) -> Result<Option<Execution>, StoreError> {
        Ok(self.saved_session(session)?.execution)
    }
}
