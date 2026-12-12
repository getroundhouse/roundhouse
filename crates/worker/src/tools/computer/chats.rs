//! Each chat's helper, which the worker starts as the chat first uses an app, and ends with the chat's agent, as
//! `docs/decisions/computer-use-helper.md` says.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use computer::{Action, Answer, Failed, Helper, Limits};
use parking_lot::Mutex;
use process::{Environment, Program};
use protocol::model::SessionId;

/// The program that runs a chat's helper: the daemon in [`computer::HELPER_MODE`], or a stand-in in a test.
#[derive(Clone, Debug)]
pub struct ComputerHelper(pub Program);

/// The helpers of the chats whose agents are running, each started once its chat first uses an app.
pub(crate) struct Computers {
    helper: ComputerHelper,
    /// What the helper is given beyond the worker's own environment, as every process the worker starts is.
    machine: Environment,
    /// Where each helper's PID is recorded beside the agents', so that what ends a killed worker's processes ends its
    /// helpers too.
    records: PathBuf,
    limits: Limits,
    chats: Mutex<HashMap<SessionId, Arc<Chat>>>,
    /// Numbers each helper's record, since one ended at its limit can still be ending as the next starts.
    started: AtomicU64,
}

/// Why an action has no answer, which the agent is told.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Unanswered {
    #[error("This chat's agent isn't running on this worker, so it can't use apps.")]
    NotRunning,
    #[error(transparent)]
    Failed(#[from] Failed),
}

/// A chat's helper, once it has one.
#[derive(Default)]
struct Chat(tokio::sync::Mutex<Option<Arc<Helper>>>);

/// Held for as long as a chat's agent runs. Dropped, it ends the chat's helper, once any action under way is answered.
pub(crate) struct Lease {
    computers: Arc<Computers>,
    session_id: SessionId,
    chat: Arc<Chat>,
}

impl Computers {
    pub(crate) fn new(helper: ComputerHelper, machine: Environment, records: PathBuf, limits: Limits) -> Self {
        let (chats, started) = (Mutex::new(HashMap::new()), AtomicU64::new(0));
        Self { helper, machine, records, limits, chats, started }
    }

    /// Lets the chat use apps until the lease is dropped. Taken for a restarted agent, it leaves the last agent's
    /// helper to that agent's lease, which ends it as it's dropped, and the chat's next action starts another.
    pub(crate) fn lease(self: &Arc<Self>, session_id: &SessionId) -> Lease {
        let chat = Arc::new(Chat::default());
        self.chats.lock().insert(session_id.clone(), chat.clone());
        Lease { computers: self.clone(), session_id: session_id.clone(), chat }
    }

    /// The chat's helper's answer, starting a helper if the chat has none, or only one that has ended, such as at an
    /// action's limit.
    pub(crate) async fn act(&self, session_id: &SessionId, action: Action) -> Result<Answer, Unanswered> {
        let chat = self.chats.lock().get(session_id).cloned().ok_or(Unanswered::NotRunning)?;
        let helper = self.helper_of(session_id, &chat).await?;
        Ok(helper.act(action).await?)
    }

    /// Ends the chat's helper, once any action under way is answered, so the apps it opened come back to the person's
    /// screen. Its next action starts another.
    pub(crate) async fn end(&self, session_id: &SessionId) {
        let chat = self.chats.lock().get(session_id).cloned();
        if let Some(chat) = chat {
            chat.0.lock().await.take();
        }
    }

    /// Two calls at once start one helper, since the second waits for the first's.
    async fn helper_of(&self, session_id: &SessionId, chat: &Chat) -> Result<Arc<Helper>, Failed> {
        let mut helper = chat.0.lock().await;
        if let Some(running) = helper.as_ref().filter(|running| !running.is_gone()) {
            return Ok(running.clone());
        }
        let n = self.started.fetch_add(1, Ordering::Relaxed);
        let record = self.records.join(format!("computer-{session_id}-{}-{n}.pid", std::process::id()));
        let mut command = self.helper.0.command();
        self.machine.apply(&mut command);
        let started = Arc::new(Helper::start(command, self.limits, Some(record)).await?);
        *helper = Some(started.clone());
        Ok(started)
    }
}

#[cfg(test)]
impl Computers {
    /// Each chat's helper is `computer-helper-standin`, ready to answer, recording its PIDs in `records`.
    pub(crate) fn stand_in(records: PathBuf) -> Self {
        let stand_in = env!("CARGO_BIN_FILE_COMPUTER_HELPER_STANDIN_computer_helper_standin");
        Self::new(ComputerHelper(Program::new(stand_in, ["ready"])), crate::testing::given(), records, Limits::PRODUCT)
    }
}

impl Drop for Lease {
    /// Leaves the chat to a newer lease, which a restarted agent took before its last one was dropped.
    fn drop(&mut self) {
        let mut chats = self.computers.chats.lock();
        if chats.get(&self.session_id).is_some_and(|chat| Arc::ptr_eq(chat, &self.chat)) {
            chats.remove(&self.session_id);
        }
    }
}
