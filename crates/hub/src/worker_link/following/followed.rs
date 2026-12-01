use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::worker::Request;
use tokio::time::Instant;
use tokio::time::error::Elapsed;
use tracing::warn;

use super::super::WorkerLink;

/// Covers applying it in memory or writing credential files and asking git's version, with room for a busy machine.
/// The greeting starts it after hello, and later sets include time spent queueing.
pub(in super::super) const SET_WITHIN: Duration = Duration::from_secs(10);

pub(in super::super) trait Followed: Send + 'static {
    type Set: Request<Reply = ()>;

    const CALLED: &'static str;

    /// It counts as the last sent from then on.
    fn set(&mut self) -> Self::Set;

    fn applied(&mut self, link: &WorkerLink);

    /// `true` once the hub has another than the last sent, or `false` once the link has nothing to follow.
    fn changed(&mut self) -> impl Future<Output = bool> + Send;

    /// `Ok` where the worker is used on, or the error it has failed with.
    fn refused(&mut self, link: &WorkerLink, refused: ApiError) -> Result<(), ApiError>;
}

/// Sends the newest each time, so one that changes twice while the worker applies a set is sent only the second. Each
/// link follows on a task of its own, so a slow worker holds up only its own link.
pub(in super::super) struct Following<F> {
    link: Arc<WorkerLink>,
    followed: F,
}

impl<F: Followed> Following<F> {
    pub(in super::super) fn new(link: Arc<WorkerLink>, followed: F) -> Self {
        Self { link, followed }
    }

    pub(in super::super) async fn queue(
        &mut self,
    ) -> Result<impl Future<Output = Result<(), ApiError>> + use<F>, ApiError> {
        let set = self.followed.set();
        self.link.send(set).await
    }

    /// One that doesn't answer by `deadline`, or whose connection ended first, has failed.
    pub(in super::super) async fn answered(
        &mut self,
        answer: impl Future<Output = Result<(), ApiError>>,
        deadline: Instant,
    ) -> Result<(), ApiError> {
        let answered = tokio::time::timeout_at(deadline, answer).await;
        self.taken(answered)
    }

    /// A link whose worker fails a set is ended, so it can't go on with what the hub no longer has, such as pushing as
    /// a default that's since been disconnected.
    pub(in super::super) async fn follow(mut self) {
        loop {
            tokio::select! {
                changed = self.followed.changed() => if !changed { return },
                () = self.link.wait_closed() => return,
            }
            // Queueing waits too, while the link's lines aren't being written.
            let answered = tokio::time::timeout(SET_WITHIN, async { self.queue().await?.await }).await;
            let Err(e) = self.taken(answered) else { continue };
            // One that's closing, as when the hub stops it or leaves it to the next hub, has had its last set.
            let link = &self.link;
            if link.is_open() {
                warn!(
                    name: "worker.set_failed",
                    link = %link,
                    what = F::CALLED,
                    error = e.message,
                    "Ending a worker's link, which failed what the hub set on it"
                );
                link.kill();
            }
            return;
        }
    }

    fn taken(&mut self, answered: Result<Result<(), ApiError>, Elapsed>) -> Result<(), ApiError> {
        match answered {
            Ok(Ok(())) => {
                self.followed.applied(&self.link);
                Ok(())
            }
            Ok(Err(refused)) => self.followed.refused(&self.link, refused),
            Err(_) => {
                let message = format!("the worker didn't answer its {} within {SET_WITHIN:?}", F::CALLED);
                Err(ApiError::new(ErrorCode::Worker, message))
            }
        }
    }
}
