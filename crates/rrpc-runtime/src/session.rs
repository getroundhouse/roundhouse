use std::sync::Arc;
use std::time::SystemTime;

use parking_lot::Mutex;
use rrpc_core::{Error, Link, Opening, OperationId, Request, Result, Task};
use tokio::sync::{Semaphore, watch};
use uuid::Uuid;

use crate::{Limits, Transport};

#[derive(Clone)]
pub struct Session {
    pub(crate) connection: watch::Sender<Arc<dyn Transport>>,
    pub(crate) limits: Limits,
    pub(crate) calls: Arc<Semaphore>,
    pub(crate) watches: Arc<Semaphore>,
    pub(crate) lanes: Arc<Mutex<crate::order::Lanes>>,
}

impl Session {
    pub fn new(transport: impl Transport, limits: Limits) -> Self {
        Self {
            connection: watch::channel(Arc::new(transport) as Arc<dyn Transport>).0,
            limits,
            calls: Arc::new(Semaphore::new(limits.calls)),
            watches: Arc::new(Semaphore::new(limits.watches)),
            lanes: Arc::default(),
        }
    }

    /// Supply an authenticated, renegotiated link. Pending commands never follow it.
    /// Ordering is scoped to a connection. Serialize replacement with admission
    /// and reconcile pending operations before allowing dependent calls.
    pub fn replace(&self, transport: impl Transport) -> Result<()> {
        let mut lanes = self.lanes.lock();
        if self.connection.borrow().peer() != transport.peer() {
            return Err(Error::Unauthorized);
        }
        *lanes = crate::order::Lanes::default();
        self.connection.send_replace(Arc::new(transport));
        Ok(())
    }
}

impl Link for Session {
    fn identity(&self, key: Option<Vec<u8>>) -> Result<OperationId> {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_err(|_| Error::Internal)?;
        OperationId::new(
            key.unwrap_or_else(|| Uuid::new_v4().as_bytes().to_vec()),
            u64::try_from(now.as_millis()).map_err(|_| Error::Internal)?,
        )
    }

    fn exchange(&self, request: Request) -> Task<'_, Opening> {
        Box::pin(self.start(request))
    }
}
