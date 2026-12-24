use protocol::client::ApiError;
use rrpc::Error;
use tokio::task::JoinHandle;
use tracing::Span;

use super::Hub;
use crate::error::{internal, log_internal};
use crate::store::{Store, StoreError, operations};

impl Hub {
    /// Translate the result for callers that return a JSON API error.
    pub(crate) async fn blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let store = self.store.clone();
        off_thread(move || f(&store)).await
    }

    /// Run a typed caller's read in its request span. Dropping the wait leaves a running closure to finish.
    pub(crate) async fn read_store<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
    ) -> rrpc::Result<T> {
        let store = self.store.clone();
        spawn_in_span(move || f(&store))
            .await
            .map_err(|error| {
                log_internal(&error);
                Error::Internal
            })?
            .map_err(StoreError::rpc_failure)
    }

    /// Pass the operation ID only to the write that commits the RPC. Other writes in the same
    /// handler, such as setting a title after a prompt, must never claim its receipt.
    pub(crate) async fn committing<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let store = self.store.clone();
        off_thread(operations::on_writer(move || f(&store))).await
    }
}

pub(crate) async fn off_thread<T: Send + 'static, E: Into<ApiError> + Send + 'static>(
    f: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<T, ApiError> {
    spawn_in_span(f).await.map_err(|e| internal(e.to_string()))?.map_err(Into::into)
}

fn spawn_in_span<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    let span = Span::current();
    tokio::task::spawn_blocking(move || span.in_scope(f))
}

#[cfg(test)]
mod tests {
    use protocol::client::ApiError;
    use tracing::Instrument as _;

    #[tokio::test]
    async fn what_runs_off_the_async_threads_is_in_the_spans_its_asked_for_in() {
        let _logs = telemetry_sdk::testing::Logs::capture();
        let named = || Ok::<_, ApiError>(tracing::Span::current().metadata().map(tracing::Metadata::name));

        let within = super::off_thread(named).instrument(crate::spans::request(1, 2)).await.unwrap();

        assert_eq!(within, Some("request"));
    }
}
