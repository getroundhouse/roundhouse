use std::sync::Arc;
use std::time::Instant;

use rusqlite::Transaction;

use super::{Counted, Hub};
use crate::incoming::ClientAccess;
use crate::store::StoreError;

pub(crate) struct Edit<'a> {
    pub(crate) hub: &'a Arc<Hub>,
    access: &'a ClientAccess,
    deadline: Instant,
    _count: Counted,
}

impl<'a> Edit<'a> {
    pub(crate) fn new(hub: &'a Arc<Hub>, access: &'a ClientAccess, deadline: Instant) -> rrpc::Result<Self> {
        access.registered()?;
        Ok(Self { hub, access, deadline, _count: Counted::request(hub) })
    }

    pub(crate) fn admission(&self) -> (Instant, ClientAccess) {
        (self.deadline, self.access.clone())
    }

    pub(crate) async fn read<T>(&self, read: impl Future<Output = T>) -> rrpc::Result<T> {
        self.access.read_until(self.deadline, read).await
    }

    /// Only waiting for the writer can time out. Once admitted, finish the commit and its follow-up together.
    pub(crate) async fn write<T: Send + 'static>(
        &self,
        write: impl FnOnce(&Transaction<'_>) -> Result<T, StoreError> + Send + 'static,
    ) -> rrpc::Result<T> {
        let (access, deadline) = (self.access.clone(), self.deadline);
        self.hub
            .blocking(move |store| store.transaction_until(deadline, || access.registered(), write))
            .await
            .map_err(|_| rrpc::Error::Internal)?
    }
}
