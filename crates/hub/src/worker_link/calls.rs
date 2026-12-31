//! The one way a hub calls a worker. Each request names the service method that carries it, so a caller has only the
//! request to give and the reply to handle.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::client::{ApiError, ErrorCode};
use rrpc::{Error, Task};

use super::WorkerLink;

/// What a worker says of a call it took. A refusal keeps its code and message for whoever asked.
pub(crate) type Answered<T> = Result<T, ApiError>;

/// A request to a worker. Declare each with [`worker_calls!`](crate::worker_link::worker_calls).
pub(crate) trait WorkerCall: Send + Sized {
    type Client: From<rrpc::Client>;
    type Reply: Send + 'static;

    /// Admits the call before it returns, which keeps calls with one ordering key in the order they were made.
    fn admit(self, client: &Self::Client) -> rrpc::Result<Task<'static, Answered<Self::Reply>>>;
}

/// The worker gave no answer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Unanswered {
    /// The call left the hub, so the worker may have done what was asked.
    pub(crate) sent: bool,
    pub(crate) error: Error,
}

impl From<Unanswered> for ApiError {
    fn from(unanswered: Unanswered) -> Self {
        failed(unanswered.error)
    }
}

/// `Request => method -> Reply` for each call of one service. The method takes the request whole, and answers
/// `Query<Result<Reply, ApiError>>` or `Command<Result<Reply, ApiError>>`. `Request => snapshot method -> Reply` is for
/// a reply that can outgrow a frame, whose method answers `Snapshot<Result<Reply, ApiError>>`. It's sent as it's first
/// awaited, so it keeps no place among other calls.
macro_rules! worker_calls {
    ($client:ty { $($calls:tt)* }) => { $crate::worker_link::worker_calls!(@each $client; $($calls)*); };
    (@each $client:ty;) => {};
    (@each $client:ty; $request:ty => snapshot $method:ident -> $reply:ty $(, $($rest:tt)*)?) => {
        $crate::worker_link::worker_calls!(@one $client; $request; $reply; |client, request| {
            Ok(Box::pin(client.$method(request).snapshot()))
        });
        $crate::worker_link::worker_calls!(@each $client; $($($rest)*)?);
    };
    (@each $client:ty; $request:ty => $method:ident -> $reply:ty $(, $($rest:tt)*)?) => {
        $crate::worker_link::worker_calls!(@one $client; $request; $reply; |client, request| {
            Ok(Box::pin(client.$method(request).enqueue()?))
        });
        $crate::worker_link::worker_calls!(@each $client; $($($rest)*)?);
    };
    (@one $client:ty; $request:ty; $reply:ty; |$on:ident, $asked:ident| $admit:block) => {
        impl $crate::worker_link::WorkerCall for $request {
            type Client = $client;
            type Reply = $reply;

            fn admit(
                self,
                $on: &Self::Client,
            ) -> rrpc::Result<rrpc::Task<'static, $crate::worker_link::Answered<$reply>>> {
                let $asked = self;
                $admit
            }
        }
    };
}
pub(crate) use worker_calls;

impl WorkerLink {
    /// Sent once and never again on another connection. A command goes on at the worker if the caller leaves or its
    /// time runs out, and a query is cancelled.
    pub(crate) async fn call<R: WorkerCall>(&self, request: R) -> Result<R::Reply, ApiError> {
        self.ask(request).await?
    }

    /// As [`call`](Self::call), for a caller that has to tell a worker's refusal from no answer, after which what was
    /// asked may have been done.
    pub(crate) async fn ask<R: WorkerCall>(&self, request: R) -> Result<Answered<R::Reply>, Unanswered> {
        let not_sent = |error| Unanswered { sent: false, error };
        let _under_way = UnderWay::on(self);
        let answer = request.admit(&self.rpc().map(R::Client::from).map_err(not_sent)?).map_err(not_sent)?;
        answer.await.map_err(|error| Unanswered { sent: true, error })
    }

    /// Admits the call at once, for one that has to keep its place among others with the same ordering key. An error
    /// here means nothing was sent.
    pub(crate) fn send<R: WorkerCall>(
        &self,
        request: R,
    ) -> Result<impl Future<Output = Result<R::Reply, ApiError>> + Send + use<R>, ApiError> {
        let under_way = UnderWay::on(self);
        let answer = request.admit(&self.service()?).map_err(failed)?;
        Ok(async move {
            let _under_way = under_way;
            answer.await.map_err(failed)?
        })
    }

    /// A service's client, for its subscriptions. Its watches end with this connection, so whatever keeps one opens
    /// another when the hub takes up the worker's next link.
    pub(crate) fn service<C: From<rrpc::Client>>(&self) -> Result<C, ApiError> {
        self.rpc().map(C::from).map_err(failed)
    }
}

pub(super) struct UnderWay(Arc<AtomicUsize>);

impl UnderWay {
    pub(super) fn on(link: &WorkerLink) -> Self {
        let calls = link.state().under_way.clone();
        calls.fetch_add(1, Ordering::SeqCst);
        Self(calls)
    }
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A call that ended with no answer from the service. After a timeout or a lost connection the worker may still have
/// done what was asked.
pub(crate) fn failed(error: Error) -> ApiError {
    let (code, message) = match error {
        Error::Timeout => (ErrorCode::Worker, "the worker didn't answer in time"),
        Error::Disconnected | Error::GenerationLost => (ErrorCode::Worker, "the connection to the worker was lost"),
        Error::Unsupported | Error::Incompatible => (ErrorCode::Unsupported, "the worker doesn't know this request"),
        Error::Overloaded | Error::Unavailable => (ErrorCode::Unavailable, "the worker can't take this now"),
        Error::Unauthorized => (ErrorCode::Worker, "the worker refused this connection"),
        Error::Malformed | Error::Conflict | Error::Expired | Error::TooLarge | Error::Internal | Error::Lagged => {
            return ApiError::new(ErrorCode::Worker, format!("the call to the worker failed: {error}"));
        }
    };
    ApiError::new(code, message)
}

#[cfg(test)]
#[test]
fn a_call_an_older_worker_doesnt_recognize_reaches_the_client_as_unsupported() {
    let unanswered = Unanswered { sent: true, error: Error::Unsupported };
    assert_eq!(ApiError::from(unanswered).code, ErrorCode::Unsupported);
}
