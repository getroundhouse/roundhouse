//! What was delivered, as whoever delivered it waits for its answer.

use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use delivery::{Stamp, Withdrawn};
use tokio::sync::oneshot;

use crate::request::{Failed, Request};
use crate::shared::Shared;

/// A request that has to arrive, on its way: wait on it for its reply, which comes once, however many connections
/// that takes. It fails only if the other end is gone for good.
///
/// Dropping it doesn't take the request back. It still arrives, and its reply reaches nobody. So a request that
/// mustn't happen late is taken back with [`Delivery::withdraw`], which says whether the other end can have it.
#[must_use = "a delivery is waited on for its reply, or taken back"]
pub struct Delivery<Out, In, R> {
    pub(crate) shared: Arc<Shared<Out, In>>,
    pub(crate) stamp: Stamp,
    pub(crate) answer: oneshot::Receiver<Result<In, Failed<In>>>,
    pub(crate) request: PhantomData<fn() -> R>,
}

impl<Out, In, R> Delivery<Out, In, R> {
    /// Takes the request back, so no later connection is given it, and says whether the other end can have it: it
    /// can't if it was never written on a connection.
    pub fn withdraw(self) -> Withdrawn<Out> {
        self.shared.end.lock().withdraw(self.stamp)
    }
}

impl<Out, In, R: Request<Out, In>> Future for Delivery<Out, In, R> {
    type Output = Result<R::Reply, Failed<In>>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.answer).poll(cx).map(read_as::<Out, In, R>)
    }
}

/// What came back, as the reply `R` names.
pub(crate) fn read_as<Out, In, R: Request<Out, In>>(
    answered: Result<Result<In, Failed<In>>, oneshot::error::RecvError>,
) -> Result<R::Reply, Failed<In>> {
    // Nobody is left to answer once the link has let go of who waited.
    let answer = answered.map_err(|_| Failed::Gone)??;
    R::reply(answer).map_err(Failed::Unexpected)
}
