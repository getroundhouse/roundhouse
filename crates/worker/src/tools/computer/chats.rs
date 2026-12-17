//! Each chat's helper, which the worker starts as the chat first uses an app, and ends with the chat's agent, as
//! `docs/decisions/computer-use-helper.md` says.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use agents::AgentProcess;
use computer::{Action, Answer, Failed, Helper, Limits};
use parking_lot::Mutex;
use process::{Environment, Program};
use protocol::model::{RunId, SessionId};
use protocol::worker::ToolsToken;

use crate::tools::Caller;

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
    chats: Mutex<HashMap<SessionId, Arc<Launch>>>,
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

struct Launch {
    caller: Arc<Caller>,
    token: ToolsToken,
    run: RunId,
    process: OnceLock<Arc<dyn AgentProcess>>,
    helper: tokio::sync::Mutex<Option<Arc<Helper>>>,
}

/// A request waiting for its body or the hub holds only the caller, so it cannot keep a helper running.
pub(crate) struct Lease {
    computers: Arc<Computers>,
    launch: Arc<Launch>,
}

impl Lease {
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
        Self { helper, machine, records, limits, chats, started }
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

    pub(super) fn run(&self, caller: &Caller) -> Option<RunId> {
        self.launch(caller).map(|launch| launch.run)
    }

    pub(in crate::tools) async fn act(&self, caller: &Caller, action: Action) -> Result<Answer, Unanswered> {
        let helper = self.helper_of(caller).await?;
        Ok(helper.act(action).await?)
    }

    pub(in crate::tools) async fn end(&self, caller: &Caller) {
        if let Some(launch) = self.launch(caller) {
            launch.helper.lock().await.take();
        }
    }

    /// Serialize starts. The helper itself serializes actions, so a refusal can still end it during an action.
    async fn helper_of(&self, caller: &Caller) -> Result<Arc<Helper>, Unanswered> {
        let launch = self.launch(caller).ok_or(Unanswered::NotRunning)?;
        let mut helper = launch.helper.lock().await;
        self.run(caller).ok_or(Unanswered::NotRunning)?;
        if let Some(running) = helper.as_ref().filter(|running| !running.is_gone()) {
            return Ok(running.clone());
        }
        let started = Arc::new(self.start(&caller.session_id).await?);
        self.run(caller).ok_or(Unanswered::NotRunning)?;
        *helper = Some(started.clone());
        Ok(started)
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
        let stand_in = env!("CARGO_BIN_FILE_COMPUTER_HELPER_STANDIN_computer_helper_standin");
        Self::new(ComputerHelper(Program::new(stand_in, ["ready"])), crate::testing::given(), records, Limits::PRODUCT)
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
