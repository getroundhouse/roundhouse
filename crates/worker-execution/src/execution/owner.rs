use std::pin::pin;
use std::sync::Arc;

use agent_interface::REPLY_WAIT;
use protocol::model::{ClientMessageId, Seq};
use protocol::worker::executions::Execution;
#[cfg(test)]
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::watch;
use tokio::time::{Instant, timeout_at};
use tracing::{Instrument as _, warn};

use super::lane::{Command, Lane, Takes};
use super::run::Agent;
use super::run_output::RunOutput;
use super::{Connection, Fact};

/// A chat's execution. Dropping it closes it, and what it was running is ended.
pub(super) struct ExecutionOwner {
    lane: Arc<Lane>,
    ended: watch::Receiver<Option<Result<(), String>>>,
}

impl ExecutionOwner {
    #[cfg(test)]
    pub(super) fn open(facts: mpsc::UnboundedSender<Fact>) -> Self {
        Self::start(Lane::new(), move |fact, _| {
            let _ = facts.send(fact);
            false
        })
    }

    pub(super) fn start(lane: Arc<Lane>, report: impl Fn(Fact, bool) -> bool + Send + 'static) -> Self {
        let (ending, ended) = watch::channel(None);
        let mut owner = Owner {
            lane: Arc::clone(&lane),
            report: Box::new(report),
            gap: false,
            shown: None,
            agent: None,
            giving: None,
            classifying: false,
            terminating: false,
        };
        // Every open can now see the initial execution before any observation.
        owner.show_execution();
        // The owner closes admission before a waiter can learn that the task failed.
        let task = async move {
            let result = owner.run().await;
            if result.is_err() {
                owner.abandon_agent();
            }
            if let Err(watch::error::SendError(Some(Err(error)))) = ending.send(Some(result)) {
                warn!(name: "execution.agent_not_ended", %error, "An execution was dropped and its agent wasn't seen to exit");
            }
            while let Some(request) = owner.lane.next_stop().await {
                owner.stop(request).await;
            }
        };
        tokio::spawn(task.in_current_span());
        Self { lane, ended }
    }

    #[cfg(test)]
    pub(super) fn lane(&self) -> &Arc<Lane> {
        &self.lane
    }

    /// Takes the chat over from any earlier connection. What that one admitted is still finished first.
    pub(super) fn connect(&self) -> Connection {
        self.lane.connect()
    }

    /// Closes the chat as [`ExecutionOwner::stop_admitting`] does, and waits as [`ExecutionOwner::ended`] does.
    #[cfg(test)]
    pub(super) async fn close(self) -> Result<(), String> {
        self.stop_admitting();
        self.ended().await
    }

    /// Those it has admitted still finish, and then its agent is ended. A Stop is still answered.
    pub(super) fn stop_admitting(&self) {
        self.takes_only(Takes::Stops);
    }

    pub(super) fn takes_only(&self, takes: Takes) {
        self.lane.takes_only(takes);
    }

    /// Resolves once the chat has closed, the commands it admitted have finished and its agent has been ended, even
    /// if nobody's reading. The hub may still have events to record.
    ///
    /// # Errors
    ///
    /// Nothing saw its agent exit, so it may still be running.
    pub(super) async fn ended(&self) -> Result<(), String> {
        let mut ended = self.ended.clone();
        let ended = ended.wait_for(Option::is_some).await.ok().and_then(|ended| ended.clone());
        ended.unwrap_or_else(|| Err("the execution failed before it saw its agent exit".into()))
    }
}

impl Drop for ExecutionOwner {
    fn drop(&mut self) {
        self.lane.takes_only(Takes::Nothing);
    }
}

/// The prompt being given to the agent.
pub(super) struct Giving {
    pub(super) prompt: ClientMessageId,
    /// What the agent calls it, for a compaction.
    pub(super) compaction: Option<Seq>,
    /// It was sent, though perhaps not all of it yet, and the agent didn't answer as it should have.
    pub(super) unanswered: bool,
}

pub(super) struct Owner {
    pub(super) lane: Arc<Lane>,
    report: Box<dyn Fn(Fact, bool) -> bool + Send>,
    /// After losing output, give nothing to this agent or a successor until the hub's ordered Stop.
    pub(super) gap: bool,
    pub(super) shown: Option<Execution>,
    pub(super) agent: Option<Agent>,
    pub(super) giving: Option<Giving>,
    /// A command has to say what an exit means before it's published.
    pub(super) classifying: bool,
    pub(super) terminating: bool,
}

impl Owner {
    async fn run(&mut self) -> Result<(), String> {
        let lane = Arc::clone(&self.lane);
        loop {
            let already_lost = self.gap;
            let unanswered = !self.gap && self.giving.as_ref().is_some_and(|giving| !giving.unanswered);
            tokio::select! {
                command = lane.next(unanswered) => match command {
                    Some(Command::Deliver(delivery)) => self.deliver(*delivery).await,
                    Some(Command::Control(asked)) => self.control(*asked).await,
                    Some(Command::Stop(request)) => self.stop(request).await,
                    None => break,
                },
                () = self.step() => {}
            }
            // The hub may be offline. End the run here. Its later Stop also covers commands still in transit.
            if self.gap
                && !already_lost
                && self.agent.as_ref().is_some_and(|agent| !agent.overdue)
                && let Err(error) = self.end_current().await
            {
                warn!(name: "execution.overflow_stop_failed", %error, "Couldn't confirm exit after losing chat output");
            }
        }
        self.end_current().await
    }

    fn abandon_agent(&self) {
        if let Some(process) = self.agent.as_ref().and_then(|agent| agent.process.as_ref()) {
            process.abandon();
        }
    }

    pub(super) fn unheard(&self) -> bool {
        self.agent.as_ref().is_some_and(Agent::unheard)
    }

    pub(super) fn publish(&mut self, fact: Fact) {
        self.gap |= (self.report)(fact, self.gap);
        if self.gap
            && let Some(agent) = &mut self.agent
        {
            agent.turns.revoke();
        }
    }

    /// The adapter can need output space to finish the call.
    pub(super) async fn meanwhile<T>(&mut self, call: impl Future<Output = T>) -> T {
        let mut call = pin!(call);
        loop {
            tokio::select! {
                done = &mut call => return done,
                () = self.step() => {}
            }
        }
    }

    /// Stop gives the call the time left to interrupt the turn. Closing alone allows the usual reply time.
    /// A call cut short leaves the agent only to be ended.
    pub(super) async fn while_heard<T>(&mut self, call: impl Future<Output = T>) -> Option<T> {
        let (lane, run) = (Arc::clone(&self.lane), self.agent.as_ref().map(|agent| agent.run));
        let lost = |s: &Self| s.gap || s.unheard();
        let interrupt = async {
            tokio::select! {
                () = self.read_until(lost) => if !self.gap { lane.ending_asked(run).await },
                () = lane.ending_asked(run) => {
                    let by = lane.cancel_by().unwrap_or_else(|| Instant::now() + REPLY_WAIT);
                    let _ = timeout_at(by, self.read_until(lost)).await;
                }
            }
        };
        let done = tokio::select! {
            biased;
            done = call => Some(done),
            () = interrupt => None,
        };
        // Losing output has its own way to end the agent.
        if done.is_none()
            && !self.gap
            && let Some(agent) = &mut self.agent
        {
            agent.overdue = true;
        }
        done
    }

    pub(super) async fn read_until(&mut self, done: impl Fn(&Self) -> bool) {
        while !done(self) {
            self.step().await;
        }
    }

    async fn step(&mut self) {
        let Some(output) = self.agent.as_mut().and_then(|agent| agent.output.as_mut()) else {
            return std::future::pending().await;
        };
        let next = output.next().await;
        self.heard(next);
    }

    /// Reads what the agent has already said, without waiting for more or going on for as long as it talks.
    pub(super) async fn catch_up(&mut self) {
        let said = self.agent.as_ref().and_then(|agent| agent.output.as_ref()).map_or(0, RunOutput::waiting);
        for _ in 0..=said {
            let Some(output) = self.agent.as_mut().and_then(|agent| agent.output.as_mut()) else { return };
            match output.already_said().await {
                Ok(said) => self.heard(Some(said)),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.heard(None),
            }
        }
    }
}

// The lane outlives this task. A panic must leave no connection able to admit more work.
impl Drop for Owner {
    fn drop(&mut self) {
        self.lane.takes_only(Takes::Nothing);
        self.abandon_agent();
    }
}
