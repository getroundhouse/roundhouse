use rrpc_core::{Admission, Error, Result};
use tokio::task::JoinHandle;

/// Dropping a registration drops only its own wait and receiver.
pub struct Optional<T>(JoinHandle<Result<T>>);

impl<T> Drop for Optional<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl<T> Optional<T> {
    pub async fn finish(mut self) -> Result<T> {
        (&mut self.0).await.map_err(|_| Error::Disconnected)?
    }
}

/// The host groups required and optional readers. Each registration retains its
/// independent deadline and result. No dependent client escapes a required refusal.
pub async fn register<T, R, U>(
    required: impl Future<Output = Result<Admission<T, R>>>,
    optional: impl Future<Output = Result<U>> + Send + 'static,
) -> Result<Admission<(T, Optional<U>), R>>
where
    U: Send + 'static,
{
    let optional = Optional(tokio::spawn(optional));
    match required.await? {
        Admission::Accepted(value) => Ok(Admission::Accepted((value, optional))),
        Admission::Refused(reason) => Ok(Admission::Refused(reason)),
    }
}
