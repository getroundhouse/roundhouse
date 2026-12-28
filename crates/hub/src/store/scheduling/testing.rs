use protocol::model::SessionId;
use protocol::worker::sessions::Execution;

use super::super::{Store, StoreError, lock};
use super::read_session;
use crate::scheduling::SavedSession;

impl Store {
    pub(crate) fn saved_session(&self, session: &SessionId) -> Result<SavedSession, StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        read_session(&tx, session)
    }

    /// The last its worker reported.
    pub fn recorded_execution(&self, session: &SessionId) -> Result<Option<Execution>, StoreError> {
        Ok(self.saved_session(session)?.execution)
    }
}
