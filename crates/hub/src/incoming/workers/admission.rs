use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use connection_iroh::{Connection, RecvStream, SendStream, read_frame, remote_key, write_frame};
use protocol::client::{ApiError, ErrorCode, Outcome};
use protocol::dialing::{Admission, Admitted, TicketSecret};
use protocol::model::InstanceId;
use tracing::{info, warn};

use super::older::Older;
use crate::incoming::routing::{CLOSED_WITHIN, REFUSED};
use crate::store::{Store, StoreError, WorkerAdmission};

/// One budget for reading the ticket, waiting for the writer and answering the worker.
const ADMISSION_WITHIN: Duration = Duration::from_secs(10);

/// The same worker can arrive at either endpoint. Its ticket and any previous admission belong to the hub.
pub(crate) struct Workers {
    pub(super) store: Arc<Store>,
    older: Older,
}

impl Workers {
    pub(in crate::incoming) fn new(store: Arc<Store>) -> Self {
        Self { store, older: Older::default() }
    }

    /// Waits for a worker from before Worker 7 to dial from the instance. It stays connected for as long as the
    /// connection is kept.
    pub(crate) async fn older_dialed(&self, instance_id: &InstanceId) -> Connection {
        self.older.dialed(instance_id).await
    }

    pub(in crate::incoming) async fn admit_older(
        &self,
        connection: Connection,
        stopping: &AtomicBool,
    ) -> Result<(), ApiError> {
        if let Some((instance_id, _, _)) = self.authorize(&connection, stopping, Store::admit_worker).await? {
            self.older.arrive(instance_id, connection);
        }
        Ok(())
    }

    pub(crate) async fn authorize(
        &self,
        connection: &Connection,
        stopping: &AtomicBool,
        redeem: impl FnOnce(&Store, &TicketSecret, &str, Instant) -> Result<WorkerAdmission, StoreError> + Send + 'static,
    ) -> Result<Option<(InstanceId, SendStream, RecvStream)>, ApiError> {
        let deadline = Instant::now() + ADMISSION_WITHIN;
        let admission = async {
            let failed = |e: &dyn std::fmt::Display| ApiError::new(ErrorCode::Worker, e.to_string());
            let (mut send, mut recv) = connection.accept_bi().await.map_err(|e| failed(&e))?;
            let admission: Admission = read_frame(&mut recv).await.map_err(|e| failed(&e))?;
            // A worker that connected before shutdown can still need its ticket for the next hub.
            if stopping.load(Ordering::SeqCst) {
                connection.close(REFUSED.into(), b"the hub is stopping");
                return Ok(None);
            }
            let key = remote_key(connection);
            let owned = key.clone();
            let store = self.store.clone();
            let admitted = tokio::task::spawn_blocking(move || redeem(&store, &admission.secret, &owned, deadline))
                .await
                .map_err(|e| failed(&e))??;
            let instance_id = match admitted {
                WorkerAdmission::Admitted(instance) => instance,
                WorkerAdmission::Cancelled => {
                    connection.close(0u32.into(), b"admission cancelled");
                    return Ok(None);
                }
                WorkerAdmission::Invalid => {
                    let refused =
                        ApiError::new(ErrorCode::Unauthorized, "the ticket has been used, or was never the hub's");
                    // So the worker reads why before the connection closes.
                    let _ = write_frame(&mut send, &Outcome::<Admitted>::Error(refused.clone())).await;
                    let _ = send.finish();
                    let _ = tokio::time::timeout(CLOSED_WITHIN, send.stopped()).await;
                    connection.close(REFUSED.into(), b"refused");
                    warn!(name: "dialed.refused", worker = %key, "Refused a worker whose ticket the hub doesn't hold");
                    return Ok(None);
                }
            };
            write_frame(&mut send, &Outcome::Response(Admitted { instance_id: instance_id.clone() }))
                .await
                .map_err(|e| failed(&e))?;
            info!(name: "dialed.admitted", %instance_id, worker = %key, "Admitted a worker that dialed");
            Ok(Some((instance_id, send, recv)))
        };
        tokio::time::timeout_at(deadline.into(), admission).await.unwrap_or_else(|_| {
            connection.close(0u32.into(), b"worker admission timed out");
            Err(ApiError::new(ErrorCode::Worker, format!("worker admission took longer than {ADMISSION_WITHIN:?}")))
        })
    }
}
