use protocol::model::{ApprovalId, SessionId};

use super::progress::Failing;
use crate::store::{Store, StoreError, StoredSession};

/// Read in one place so whatever starts one starts it from all of them.
pub(crate) struct Starting {
    pub(crate) stored: StoredSession,
    pub(crate) open_approvals: Vec<ApprovalId>,
    pub(super) failing: Option<Failing>,
}

impl Starting {
    pub(crate) fn read(store: &Store, id: &SessionId) -> Result<Self, StoreError> {
        let (stored, open_approvals) = (store.get_session(id)?, store.open_approvals(id)?);
        Ok(Self { stored, open_approvals, failing: Failing::recorded(store, id)? })
    }

    /// Makes one from the record alone, as a test that makes the record by hand starts one.
    #[cfg(test)]
    pub(crate) fn of(stored: StoredSession) -> Self {
        Self { stored, open_approvals: Vec::new(), failing: None }
    }
}
