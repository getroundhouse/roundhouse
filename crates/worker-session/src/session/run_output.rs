use std::pin::Pin;

use agents::AgentOutput;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TryRecvError;

/// What the worker adds to a run's output before the session reports it.
pub trait Enrich: Send {
    /// Called once with each thing the agent says, in order.
    fn enrich(&mut self, said: AgentOutput) -> Enriched;

    /// Resolves when there's something to report that the agent didn't say, such as tools listed late. It never
    /// resolves if there's nothing. The session drops it and calls again after each thing the agent says, so the
    /// future must be safe to cancel.
    fn more(&mut self) -> Pin<Box<dyn Future<Output = AgentOutput> + Send + '_>>;
}

#[expect(clippy::large_enum_variant, reason = "it's taken apart as soon as it's made")]
pub enum Enriched {
    Ready(AgentOutput),
    /// It needs files read. Nothing the agent says after it is reported first.
    Reading(Reading),
}

pub type Reading = Pin<Box<dyn Future<Output = AgentOutput> + Send>>;

pub(super) struct RunOutput {
    agent: mpsc::Receiver<AgentOutput>,
    enrich: Option<Box<dyn Enrich>>,
    /// Kept here so a command that arrives meanwhile loses none of it.
    reading: Option<Reading>,
}

impl RunOutput {
    pub(super) fn new(agent: mpsc::Receiver<AgentOutput>, enrich: Option<Box<dyn Enrich>>) -> Self {
        Self { agent, enrich, reading: None }
    }

    /// `None` once the agent has said all it will. Safe to drop and call again.
    pub(super) async fn next(&mut self) -> Option<AgentOutput> {
        loop {
            if self.reading.is_some() {
                return self.read().await;
            }
            let Some(enrich) = &mut self.enrich else { return self.agent.recv().await };
            let said = tokio::select! {
                said = self.agent.recv() => said?,
                more = enrich.more() => return Some(more),
            };
            if let Some(said) = self.take(said) {
                return Some(said);
            }
        }
    }

    /// The next thing the agent has said already. Waits only for files it names. Safe to drop and call again.
    pub(super) async fn already_said(&mut self) -> Result<AgentOutput, TryRecvError> {
        if self.reading.is_none() {
            let said = self.agent.try_recv()?;
            if let Some(said) = self.take(said) {
                return Ok(said);
            }
        }
        self.read().await.ok_or(TryRecvError::Empty)
    }

    /// How many things the agent has said that the session has yet to report.
    pub(super) fn waiting(&self) -> usize {
        self.agent.len() + usize::from(self.reading.is_some())
    }

    /// `None` if it has to be read first.
    fn take(&mut self, said: AgentOutput) -> Option<AgentOutput> {
        let enriched = match &mut self.enrich {
            Some(enrich) => enrich.enrich(said),
            None => Enriched::Ready(said),
        };
        match enriched {
            Enriched::Ready(said) => Some(said),
            Enriched::Reading(reading) => {
                self.reading = Some(reading);
                None
            }
        }
    }

    async fn read(&mut self) -> Option<AgentOutput> {
        let said = self.reading.as_mut()?.await;
        self.reading = None;
        Some(said)
    }
}
