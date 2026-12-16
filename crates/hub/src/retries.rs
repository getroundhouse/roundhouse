//! A duplicate arriving while its first call is running waits for that answer, even across connections.
//! After it finishes, the handler looks up the record by ID again. The record may have changed in the meantime.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Write};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{RpcId, SessionId};
use protocol::rpc::Retry;
use protocol::worker::{AskReply, Propose, Revise, WorkerAsk};
use ring::digest::{Context, SHA256};
use serde::Serialize;
use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::hub::Hub;
use crate::store::operations::{Operation, Pending, Previous, Saved};

type Digest = [u8; 32];
type Answer<R> = Result<R, ApiError>;

// As long as the longest worker ask waits for an answer. Bound the history of successful requests even on
// a busy hub. Keeping two digests per entry avoids retaining prompts, file contents or the replies themselves.
const WINDOW: Duration = Duration::from_mins(10);
const HISTORY: usize = 4096;

pub(crate) struct Attempts<R>(Mutex<Calls<R>>);

struct Calls<R> {
    running: HashMap<Digest, Running<R>>,
    finished: HashMap<Digest, Digest>,
    expiry: VecDeque<(Instant, Digest)>,
}

struct Running<R> {
    durable: bool,
    input: Digest,
    waiting: Vec<oneshot::Sender<Answer<R>>>,
}

impl<R> Default for Attempts<R> {
    fn default() -> Self {
        Self(Mutex::new(Calls { running: HashMap::new(), finished: HashMap::new(), expiry: VecDeque::new() }))
    }
}

pub(crate) enum Attempt<'a, R> {
    First(First<'a, R>),
    Again(oneshot::Receiver<Answer<R>>),
}

pub(crate) struct First<'a, R> {
    attempts: &'a Attempts<R>,
    id: Option<Digest>,
    input: Digest,
}

/// Only a negotiated operation has a durable guarantee. Older peers send just the per-request key.
/// Goes at client protocol 8 for clients on 6 if 7 requires operation IDs.
/// Goes at worker protocol 8 for workers on 6 under the same condition. Keep keys used to resume multi-step work.
pub(crate) fn policy<'a>(
    method: Option<&'static str>,
    id: Option<&'a RpcId>,
    legacy: Retry<'a>,
) -> Result<Retry<'a>, ApiError> {
    let Some(id) = id else { return Ok(legacy) };
    let Some(method) = method else {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "this method cannot keep an operation ID"));
    };
    let scope = match legacy {
        Retry::Keyed { key, scope, .. } if key == id.as_str() => scope,
        Retry::Keyed { .. } => return Err(ApiError::new(ErrorCode::InvalidRequest, "the operation IDs disagree")),
        Retry::Safe | Retry::Never => None,
    };
    if id.as_str().is_empty() {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "an operation needs a nonempty ID"));
    }
    Ok(Retry::Keyed { method, key: id.as_str(), scope })
}

impl Pending {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Control => "The hub cannot confirm the outcome. Check the current state before making another call.",
            Self::StopAfterClose => {
                "The chat closed and its draft was cleared. The hub cannot confirm that its agent stopped."
            }
        }
    }
}

impl Operation {
    /// Claim the key before a worker can act. A retry must never change a later turn or undo a later edit.
    pub(crate) async fn begin_control(self, hub: &Hub) -> Result<Self, ApiError> {
        self.save_control(hub, Saved::Unconfirmed(Pending::Control)).await?;
        Ok(self.confirming(Pending::Control))
    }

    pub(crate) async fn save_control(self, hub: &Hub, saved: Saved) -> Result<Saved, ApiError> {
        self.run(hub.committing(move |store| store.save_control(saved))).await
    }
}

impl Hub {
    pub(crate) async fn recorded(&self, operation: Operation) -> Result<Option<Saved>, ApiError> {
        match self.blocking(move |store| store.previous(operation)).await? {
            Previous::New => Ok(None),
            Previous::Same(saved) => Ok(Some(saved)),
            Previous::Conflict => {
                Err(ApiError::new(ErrorCode::Conflict, "that request ID was used with different arguments"))
            }
        }
    }
}

impl Attempts<AskReply> {
    pub(crate) fn enter_ask(
        &self,
        session: &SessionId,
        ask: &WorkerAsk,
        operation_id: Option<&RpcId>,
    ) -> Result<Option<Attempt<'_, AskReply>>, ApiError> {
        let caller = Some(session.as_str());
        let policy = policy(ask.durable_method(), operation_id, ask.retry())?;
        // The MCP handler checks the parsed tool arguments and key. Discovery and reads need no receipt.
        if matches!(ask, WorkerAsk::ForwardMcp(_)) {
            return Ok(None);
        }
        // A start's follow identifies it even if the worker asks with different settings. The store
        // checks the key again in the transaction that creates the workspace, covering concurrent asks.
        if matches!(ask, WorkerAsk::StartWorkspace(_)) {
            return Ok(None);
        }
        // Reading the same Markdown twice gives its images fresh attachment IDs. The proposal keeps the first copies.
        if let WorkerAsk::Propose(Propose { proposed, call, key: _, images: _, attachments: _ }) = ask {
            return self.enter(caller, policy, operation_id.is_some(), &(proposed, call));
        }
        if let WorkerAsk::Revise(Revise { id, proposed, changed, call, key: _, images: _, attachments: _ }) = ask {
            return self.enter(caller, policy, operation_id.is_some(), &(id, proposed, changed, call));
        }
        self.enter(caller, policy, operation_id.is_some(), ask)
    }
}

impl<R> Attempts<R> {
    // An open approval alone can't tell a test whether a retry has reached the same call.
    #[cfg(test)]
    pub(crate) fn has_waiting_retry(&self) -> bool {
        self.0.lock().running.values().any(|call| !call.waiting.is_empty())
    }

    pub(crate) fn enter(
        &self,
        caller: Option<&str>,
        retry: Retry<'_>,
        durable: bool,
        request: &impl Serialize,
    ) -> Result<Option<Attempt<'_, R>>, ApiError> {
        let Retry::Keyed { method, key, scope } = retry else { return Ok(None) };
        let id = digest(&(caller, method, scope, key))?;
        let input = digest(request)?;
        let mut calls = self.0.lock();
        calls.expire();
        if let Some(running) = calls.running.get_mut(&id) {
            same(running.input, input)?;
            // Goes at client protocol 8 and worker protocol 8 if both require operation IDs at 7.
            // An older peer's call can't write the receipt promised to the waiter.
            if durable && !running.durable {
                return Err(ApiError::new(
                    ErrorCode::Unavailable,
                    "an earlier call without a receipt is still running",
                ));
            }
            let (give, take) = oneshot::channel();
            running.waiting.push(give);
            return Ok(Some(Attempt::Again(take)));
        }
        if let Some(&earlier) = calls.finished.get(&id) {
            same(earlier, input)?;
        }
        calls.running.insert(id, Running { durable, input, waiting: Vec::new() });
        Ok(Some(Attempt::First(First { attempts: self, id: Some(id), input })))
    }
}

fn same(earlier: Digest, input: Digest) -> Result<(), ApiError> {
    if earlier != input {
        return Err(ApiError::new(ErrorCode::Conflict, "that request ID was used with different arguments"));
    }
    Ok(())
}

impl<R> Calls<R> {
    fn expire(&mut self) {
        let now = Instant::now();
        while let Some(&(until, id)) = self.expiry.front() {
            if until > now && self.expiry.len() <= HISTORY {
                break;
            }
            self.expiry.pop_front();
            self.finished.remove(&id);
        }
    }
}

impl<R: Clone> Attempt<'_, R> {
    /// A waiter shares the first attempt's lookup as well as its execution.
    pub(crate) fn operation(&self) -> Option<Operation> {
        match self {
            Self::First(first) => Some(Operation::new(first.id?, first.input)),
            Self::Again(_) => None,
        }
    }

    pub(crate) async fn run(self, work: impl AsyncFnOnce() -> Answer<R>) -> Answer<R> {
        match self {
            Self::First(first) => {
                let answer = work().await;
                first.finish(&answer);
                answer
            }
            Self::Again(take) => {
                drop(work);
                take.await.map_err(|_| ApiError::new(ErrorCode::Unavailable, "the original request lost its answer"))?
            }
        }
    }
}

impl<R: Clone> First<'_, R> {
    fn finish(mut self, answer: &Answer<R>) {
        let Some(id) = self.id.take() else { return };
        let waiting = {
            let mut calls = self.attempts.0.lock();
            let Some(running) = calls.running.remove(&id) else { return };
            if answer.is_ok() && calls.finished.insert(id, running.input).is_none() {
                calls.expiry.push_back((Instant::now() + WINDOW, id));
                calls.expire();
            }
            running.waiting
        };
        for give in waiting {
            let _ = give.send(answer.clone());
        }
    }
}

impl<R> Drop for First<'_, R> {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            self.attempts.0.lock().running.remove(&id);
        }
    }
}

struct Hashing(Context);

impl Write for Hashing {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn digest(value: &impl Serialize) -> Result<Digest, ApiError> {
    let mut writer = Hashing(Context::new(&SHA256));
    serde_json::to_writer(&mut writer, value).map_err(|e| crate::error::internal(e.to_string()))?;
    let mut digest = [0; 32];
    digest.copy_from_slice(writer.0.finish().as_ref());
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyed(method: &'static str, scope: &'static str) -> Retry<'static> {
        Retry::Keyed { method, key: "once", scope: Some(scope) }
    }

    #[tokio::test]
    async fn duplicates_wait_for_one_answer_and_other_callers_methods_and_chats_are_independent() {
        let calls = Attempts::default();
        let enter = |caller, method, chat, input| calls.enter(Some(caller), keyed(method, chat), false, &input);
        let first = enter("a", "create", "x", 1).unwrap().unwrap();
        let again = enter("a", "create", "x", 1).unwrap().unwrap();
        let conflict = enter("a", "create", "x", 2);
        assert_eq!(conflict.err().unwrap().code, ErrorCode::Conflict);

        for (caller, method, chat) in [("b", "create", "x"), ("a", "update", "x"), ("a", "create", "y")] {
            let separate = enter(caller, method, chat, 2).unwrap().unwrap();
            assert_eq!(separate.run(async || { Ok(2) }).await.unwrap(), 2);
        }
        let (other, original) = tokio::join!(
            biased;
            again.run(async || { panic!("a duplicate ran") }),
            first.run(async || { Ok(1) }),
        );
        assert_eq!(original.unwrap(), 1);
        assert_eq!(other.unwrap(), 1);
        assert_eq!(enter("a", "create", "x", 2).err().unwrap().code, ErrorCode::Conflict);
    }

    #[tokio::test]
    async fn a_durable_waiter_cannot_share_a_call_that_writes_no_receipt() {
        let calls = Attempts::<()>::default();
        let enter = |durable| calls.enter(None, keyed("create", "x"), durable, &1);
        let first = enter(false).unwrap().unwrap();
        assert!(matches!(enter(true), Err(e) if e.code == ErrorCode::Unavailable));
        first.run(async || Ok(())).await.unwrap();
        assert!(matches!(enter(true), Ok(Some(Attempt::First(_)))));
    }

    #[tokio::test]
    async fn losing_the_first_handler_doesnt_let_a_waiter_repeat_the_work() {
        let calls = Attempts::<()>::default();
        let begin = || calls.enter(None, keyed("create", "x"), false, &1).unwrap().unwrap();
        let first = begin();
        let again = begin();

        drop(first);

        let lost = again.run(async || panic!("the waiter ran")).await;
        assert_eq!(lost.unwrap_err().code, ErrorCode::Unavailable);
        assert!(calls.0.lock().running.is_empty());
        assert!(begin().run(async || { Ok(()) }).await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn the_argument_check_retains_only_recent_successes() {
        let calls = Attempts::default();
        let begin = |input| calls.enter(None, keyed("create", "x"), false, &input);
        let refused = begin(1).unwrap().unwrap().run(async || Err(ApiError::new(ErrorCode::InvalidRequest, "bad")));
        assert_eq!(refused.await.unwrap_err().code, ErrorCode::InvalidRequest);
        let corrected = begin(2).unwrap().unwrap();
        corrected.run(async || Ok(())).await.unwrap();
        assert_eq!(begin(3).err().unwrap().code, ErrorCode::Conflict);
        tokio::time::advance(WINDOW).await;
        assert!(begin(3).is_ok());
    }
}
