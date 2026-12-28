use protocol::client::ApiError;
use tracing::Instrument as _;

use super::{Arc, Hub};
use crate::error::internal;
use crate::hub::blocking::off_thread;
use crate::store::{Judged, Store, StoreError, operations};

impl Hub {
    /// Wake chats with new prompts even if the caller leaves during the commit.
    pub(in crate::hub) async fn judging<T: Send + 'static>(
        self: &Arc<Self>,
        change: impl FnOnce(&Store) -> Result<(T, Judged), StoreError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let (hub, store) = (self.clone(), self.store.clone());
        let write = operations::on_writer(move || change(&store));
        let done = async move {
            let (changed, judged) = off_thread(write).await?;
            hub.after_judging(judged).await;
            Ok(changed)
        };
        tokio::spawn(done.in_current_span()).await.map_err(|e| internal(e.to_string()))?
    }
}
