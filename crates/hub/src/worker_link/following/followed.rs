use protocol::client::ApiError;

use super::super::{WorkerCall, WorkerLink};

pub(in super::super) trait Followed: Send + 'static {
    type Set: WorkerCall<Reply = ()>;

    const CALLED: &'static str;

    /// It counts as the last sent from then on.
    fn set(&mut self) -> Self::Set;

    fn applied(&mut self, link: &WorkerLink);

    /// `true` once the hub has another than the last sent, or `false` once the link has nothing to follow.
    fn changed(&mut self) -> impl Future<Output = bool> + Send;

    /// `Ok` where the worker is used on, or the error it has failed with.
    fn refused(&mut self, link: &WorkerLink, refused: ApiError) -> Result<(), ApiError>;
}

/// Sends the newest each time, so one that changes twice while the worker applies a set is sent only the second.
pub(in super::super) struct Following<F>(pub(super) F);

impl<F: Followed> Following<F> {
    /// Its place among the link's other settings is kept from when this returns.
    pub(in super::super) fn send(
        &mut self,
        link: &WorkerLink,
    ) -> Result<impl Future<Output = Result<(), ApiError>> + Send + use<F>, ApiError> {
        link.send(self.0.set())
    }

    pub(in super::super) fn taken(&mut self, link: &WorkerLink, answer: Result<(), ApiError>) -> Result<(), ApiError> {
        match answer {
            Ok(()) => {
                self.0.applied(link);
                Ok(())
            }
            Err(refused) => self.0.refused(link, refused),
        }
    }

    /// Returns only once the worker has failed a set.
    pub(in super::super) async fn follow(mut self, link: &WorkerLink) -> ApiError {
        while self.0.changed().await {
            let answer = match self.send(link) {
                Ok(answer) => answer.await,
                Err(unsent) => Err(unsent),
            };
            if let Err(failed) = self.taken(link, answer) {
                return ApiError::new(failed.code, format!("it didn't take its {}: {}", F::CALLED, failed.message));
            }
        }
        std::future::pending().await
    }
}
