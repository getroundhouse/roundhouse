//! Each chat's helper, which the worker starts as the chat first uses an app, and ends with the chat's agent, as
//! `docs/decisions/computer-use-helper.md` says.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use agents::AgentProcess;
use computer::{Action, Answer, Failed, Helper, Limits};
use parking_lot::Mutex;
use process::{Environment, Program};
use protocol::model::{RunId, SessionId};
use protocol::worker::ToolsToken;

use crate::tools::Caller;

/// The program that runs a chat's helper: the worker executable in [`computer::HELPER_MODE`], or a stand-in in a test.
#[derive(Clone, Debug)]
pub struct ComputerHelper(pub Program);

#[cfg(test)]
impl ComputerHelper {
    pub(crate) fn stand_in<const N: usize>(args: [&str; N]) -> Self {
        let helper = env!("CARGO_BIN_FILE_COMPUTER_HELPER_STANDIN_computer_helper_standin");
        Self(Program::new(helper, args))
    }
}

/// The helpers of the chats whose agents are running, each started once its chat first uses an app.
pub(crate) struct Computers {
    helper: ComputerHelper,
    /// What the helper is given beyond the worker's own environment, as every process the worker starts is.
    machine: Environment,
    /// Where each helper's PID is recorded beside the agents', so that what ends a killed worker's processes ends its
    /// helpers too.
    records: PathBuf,
    limits: Limits,
    chats: Mutex<HashMap<SessionId, Arc<Launch>>>,
    /// Numbers each helper's record, since one ended at its limit can still be ending as the next starts.
    started: AtomicU64,
    #[cfg(any(test, feature = "testing"))]
    pub(in crate::tools) queued: tokio::sync::Notify,
    #[cfg(any(test, feature = "testing"))]
    pub(in crate::tools) pause: Mutex<Option<Pause>>,
}

#[cfg(any(test, feature = "testing"))]
type Pause = (tokio::sync::oneshot::Sender<()>, tokio::sync::oneshot::Receiver<()>);

/// Why an action has no answer, which the agent is told.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Unanswered {
    #[error("This chat's agent isn't running on this worker, so it can't use apps.")]
    NotRunning,
    #[error("Nothing was done, since the worker lost its hub.")]
    Disconnected,
    #[error(transparent)]
    Failed(#[from] Failed),
}

struct Launch {
    caller: Arc<Caller>,
    token: ToolsToken,
    run: RunId,
    process: OnceLock<Arc<dyn AgentProcess>>,
    helper: tokio::sync::Mutex<Option<Arc<Running>>>,
}

struct Running {
    helper: Helper,
    // A refusal can retire the helper while its earlier actions still hold handles.
    retired: AtomicBool,
}

/// A request waiting for its body or the hub holds only the caller, so it cannot keep a helper running.
pub(crate) struct Lease {
    computers: Arc<Computers>,
    launch: Arc<Launch>,
}

impl Lease {
    #[cfg(test)]
    pub(super) async fn hold_slot(&self) -> impl Drop + '_ {
        self.launch.helper.lock().await
    }

    pub(crate) fn token(&self) -> ToolsToken {
        self.launch.token.clone()
    }

    /// The process can exit before the worker finishes forwarding its output and drops the lease.
    pub(crate) fn started(&self, process: Arc<dyn AgentProcess>) {
        self.launch.process.get_or_init(|| process);
    }
}

impl Computers {
    pub(crate) fn new(helper: ComputerHelper, machine: Environment, records: PathBuf, limits: Limits) -> Self {
        let (chats, started) = (Mutex::new(HashMap::new()), AtomicU64::new(0));
        Self {
            helper,
            machine,
            records,
            limits,
            chats,
            started,
            #[cfg(any(test, feature = "testing"))]
            queued: tokio::sync::Notify::new(),
            #[cfg(any(test, feature = "testing"))]
            pause: Mutex::default(),
        }
    }

    pub(crate) fn lease(self: &Arc<Self>, caller: Arc<Caller>, run: RunId) -> Lease {
        let launch = Arc::new(Launch {
            caller,
            run,
            token: ToolsToken::new(uuid::Uuid::new_v4().to_string()),
            process: OnceLock::new(),
            helper: tokio::sync::Mutex::default(),
        });
        self.chats.lock().insert(launch.caller.session_id.clone(), launch.clone());
        Lease { computers: self.clone(), launch }
    }

    pub(in crate::tools) fn caller_for(&self, token: &ToolsToken) -> Option<Arc<Caller>> {
        // Discovery can precede the spawn reply.
        let launch = self.chats.lock().values().find(|launch| &launch.token == token).cloned()?;
        launch.process.get().is_none_or(|agent| !agent.is_gone()).then(|| launch.caller.clone())
    }

    fn launch(&self, caller: &Caller) -> Option<Arc<Launch>> {
        let launch = self.chats.lock().get(&caller.session_id).cloned()?;
        // Only the caller authenticated by this launch's computer token can use its helper.
        (std::ptr::eq(launch.caller.as_ref(), caller) && !launch.process.get()?.is_gone()).then_some(launch)
    }

    #[cfg(any(test, feature = "testing"))]
    pub(super) async fn before_acting(&self) {
        let pause = self.pause.lock().take();
        if let Some((decided, resume)) = pause {
            let _ = decided.send(());
            let _ = resume.await;
        }
    }

    pub(super) fn run(&self, caller: &Caller) -> Option<RunId> {
        self.launch(caller).map(|launch| launch.run)
    }

    #[cfg(test)]
    pub(in crate::tools) async fn act(&self, caller: &Caller, action: Action) -> Result<Answer, Unanswered> {
        let running = self.helper_of(caller, || true).await?;
        Ok(running.helper.act(action).await?)
    }

    /// Worker 7 must keep the original connection through dispatch to the helper.
    pub(super) async fn act_on(
        self: &Arc<Self>,
        caller: &Caller,
        action: Action,
        current: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Result<Answer, Unanswered> {
        let running = self.helper_of(caller, &current).await?;
        let caller = self.launch(caller).ok_or(Unanswered::NotRunning)?.caller.clone();
        let computers = Arc::downgrade(self);
        let original = Arc::downgrade(&running);
        // Another call can hold the slot while this one reaches the front of the queue.
        let answer = running.helper.enqueue(action, move || {
            current()
                && computers.upgrade().is_some_and(|c| c.run(&caller).is_some())
                && original.upgrade().is_some_and(|h| !h.retired.load(Ordering::SeqCst))
        });
        #[cfg(any(test, feature = "testing"))]
        self.queued.notify_waiters();
        Ok(answer.await?)
    }

    pub(in crate::tools) async fn end(&self, caller: &Caller, current: impl FnOnce() -> bool) {
        if let Some(launch) = self.launch(caller) {
            let mut slot = launch.helper.lock().await;
            if current()
                && let Some(running) = slot.take()
            {
                running.retired.store(true, Ordering::SeqCst);
            }
        }
    }

    /// Serialize starts. The helper itself serializes actions, so a refusal can still end it during an action.
    async fn helper_of(&self, caller: &Caller, current: impl Fn() -> bool) -> Result<Arc<Running>, Unanswered> {
        let launch = self.launch(caller).ok_or(Unanswered::NotRunning)?;
        let check = || {
            self.run(caller).ok_or(Unanswered::NotRunning)?;
            current().then_some(()).ok_or(Unanswered::Disconnected)
        };
        let mut helper = launch.helper.lock().await;
        check()?;
        if let Some(running) = helper.as_ref().filter(|running| !running.helper.is_gone()) {
            return Ok(running.clone());
        }
        let started = self.start(&caller.session_id).await?;
        check()?;
        let running = Arc::new(Running { helper: started, retired: AtomicBool::new(false) });
        *helper = Some(running.clone());
        Ok(running)
    }

    async fn start(&self, session_id: &SessionId) -> Result<Helper, Failed> {
        let n = self.started.fetch_add(1, Ordering::Relaxed);
        let record = self.records.join(format!("computer-{session_id}-{}-{n}.pid", std::process::id()));
        let mut command = self.helper.0.command();
        self.machine.apply(&mut command);
        Helper::start(command, self.limits, Some(record)).await
    }
}

#[cfg(test)]
impl Computers {
    /// Each chat's helper is `computer-helper-standin`, ready to answer, recording its PIDs in `records`.
    pub(crate) fn stand_in(records: PathBuf) -> Self {
        Self::new(ComputerHelper::stand_in(["ready"]), crate::testing::given(), records, Limits::PRODUCT)
    }
}

impl Drop for Lease {
    /// Leaves the chat to a newer lease, which a restarted agent took before its last one was dropped.
    fn drop(&mut self) {
        let mut chats = self.computers.chats.lock();
        if chats.get(&self.launch.caller.session_id).is_some_and(|chat| Arc::ptr_eq(chat, &self.launch)) {
            chats.remove(&self.launch.caller.session_id);
        }
    }
}
