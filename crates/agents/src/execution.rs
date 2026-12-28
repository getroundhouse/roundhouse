use protocol::model::ClientMessageId;
use tokio::sync::{Mutex, MutexGuard};

use crate::run::Run;
use crate::{AgentForeground, AgentOutput, ExecutionReport, HandoffOutcome};

/// The last foreground reported. Held from working out the next until it's sent, so two tasks can't report out of
/// order.
#[derive(Default)]
pub(crate) struct Reporter(Mutex<Option<AgentForeground>>);

impl Reporter {
    /// Reports the foreground if it has changed.
    pub(crate) async fn report(&self, run: &Run, foreground: impl FnOnce() -> AgentForeground) {
        let mut last = self.0.lock().await;
        let now = foreground();
        if last.as_ref() != Some(&now) {
            *last = Some(now.clone());
            run.emit(AgentOutput::Execution(ExecutionReport::Foreground(now))).await;
        }
    }

    /// Shows the foreground the outcome leaves first, so a block is never heard of before its reason.
    pub(crate) async fn settled(
        &self,
        run: &Run,
        foreground: impl FnOnce() -> AgentForeground,
        prompt: ClientMessageId,
        outcome: HandoffOutcome,
    ) {
        self.report(run, foreground).await;
        run.emit(AgentOutput::Execution(ExecutionReport::Handoff { prompt, outcome })).await;
    }

    /// Keeps the foreground and the outcome of a prompt from being reported until it's dropped.
    pub(crate) async fn hold(&self) -> MutexGuard<'_, Option<AgentForeground>> {
        self.0.lock().await
    }
}
