//! What the hub records once a run has started.

use protocol::capability::Capabilities;
use protocol::event::EventBody;
use protocol::event::diagnostic::SuppliedLogin;
use protocol::model::{RunId, Title};
use protocol::worker::sessions::AgentRun;

use super::super::StoreError;
use super::super::builds::last_agent_build_on;
use super::super::run_logins::file_run_login;
use super::reporting::Recorder;

/// What the hub sent with a launch. Only in memory, so the log says less of a run that starts as the hub restarts.
#[derive(Clone, Debug)]
pub(crate) struct RunLaunch {
    pub(crate) run: RunId,
    pub(crate) resumed: bool,
    pub(crate) login: Option<SuppliedLogin>,
}

/// What the hub knows of a worker event besides what it says.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FromWorker<'a> {
    /// Whether the handoff went on this connection.
    pub(crate) in_flight: bool,
    /// Whether a control did.
    pub(crate) asking: bool,
    pub(crate) launched: Option<&'a RunLaunch>,
    /// The worker's.
    pub(crate) build: Option<&'a str>,
    /// What to call the chat, saved with the settings the agent took.
    pub(crate) title: Option<&'a Title>,
}

impl Recorder<'_, '_> {
    /// Before the hub has recorded `run` as it is now.
    pub(super) fn run_started(&self, run: &AgentRun) -> Result<(), StoreError> {
        let Some(claims) = &run.capabilities else { return Ok(()) };
        let before = self.running().filter(|before| before.id == run.id);
        if before.is_some_and(|before| before.capabilities.is_some()) {
            return Ok(());
        }
        file_run_login(self.tx, self.session, run.id)?;
        self.log(Some(run.id), &self.agent_started(run, claims)?)?;
        Ok(())
    }

    fn agent_started(&self, run: &AgentRun, claims: &Capabilities) -> Result<EventBody, StoreError> {
        let launched = self.connected.launched.filter(|launched| launched.run == run.id);
        let build = self.connected.build.map(str::to_owned);
        let last = if build.is_some() { last_agent_build_on(self.tx, self.session)? } else { None };
        Ok(EventBody::AgentStarted {
            login: launched.and_then(|launched| launched.login),
            pid: run.pid.unwrap_or_default(),
            resumed: launched.is_some_and(|launched| launched.resumed),
            previous_build: last.filter(|last| Some(last) != build.as_ref()),
            build,
            capabilities: Some(Box::new(claims.clone())),
        })
    }
}
