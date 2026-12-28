//! What the hub asks of a stand-in worker, kept in order, and the replies a test supplies.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::future::pending;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::ApiError;
use tokio::sync::oneshot;

/// A request the hub sends a worker whole.
pub trait Call: Clone + Send + Sync + 'static {
    type Reply: Send + 'static;
}

pub enum WorkerAnswer<T> {
    Now(Result<T, ApiError>),
    /// Never answered if the sender goes.
    Later(oneshot::Receiver<Result<T, ApiError>>),
    /// As the worker's own state has it by the time the sender sends or goes.
    Hold(oneshot::Receiver<()>),
}

/// `None` leaves the answer to the worker's own state.
type Hook<R> = Arc<dyn Fn(&R) -> Option<WorkerAnswer<<R as Call>::Reply>> + Send + Sync>;

#[derive(Clone, Default)]
pub(crate) struct Hooks(HashMap<TypeId, Arc<dyn Any + Send + Sync>>);

impl Hooks {
    /// Replaces any the request had.
    pub(crate) fn set<R: Call>(&mut self, hook: impl Fn(&R) -> Option<WorkerAnswer<R::Reply>> + Send + Sync + 'static) {
        let hook: Hook<R> = Arc::new(hook);
        self.0.insert(TypeId::of::<R>(), Arc::new(hook));
    }

    pub(crate) fn extend(&mut self, others: &Self) {
        self.0.extend(others.0.iter().map(|(of, hook)| (*of, hook.clone())));
    }

    pub(crate) fn answer<R: Call>(&self, request: &R) -> Option<WorkerAnswer<R::Reply>> {
        self.0.get(&TypeId::of::<R>())?.downcast_ref::<Hook<R>>()?(request)
    }
}

/// Every request, in the order they arrived. Clones share it.
#[derive(Clone, Default)]
pub struct Asked(Arc<Mutex<Vec<Arc<dyn Any + Send + Sync>>>>);

impl Asked {
    pub(crate) fn push(&self, request: Arc<dyn Any + Send + Sync>) {
        self.0.lock().push(request);
    }

    /// Those of one kind.
    pub fn of<R: Call>(&self) -> Vec<R> {
        self.0.lock().iter().filter_map(|asked| asked.downcast_ref::<R>().cloned()).collect()
    }
}

/// Resolves to `None` where the worker's own state is to answer.
pub(crate) async fn waited<T>(answer: Option<WorkerAnswer<T>>) -> Option<Result<T, ApiError>> {
    match answer? {
        WorkerAnswer::Now(answer) => Some(answer),
        WorkerAnswer::Later(answer) => match answer.await {
            Ok(answer) => Some(answer),
            Err(_) => pending().await,
        },
        WorkerAnswer::Hold(release) => {
            let _released = release.await;
            None
        }
    }
}

/// Names the reply of each request, for a test to answer it.
macro_rules! calls {
    ($($request:ty => $reply:ty,)*) => { $(impl crate::calls::Call for $request { type Reply = $reply; })* };
}
pub(crate) use calls;
