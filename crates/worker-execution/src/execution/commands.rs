use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use agent_interface::{AgentProcess, Handoff, NotHandedOff};
use protocol::capability::Control;
use protocol::capability::turns::GoalStatus;
use protocol::client::error_chain;
use protocol::worker::executions::{Compaction, EndRunOutcome, Execution, PromptFailure, StopRequest, WorkerEvent};
use tokio::sync::{mpsc, watch};

use super::owner::{Giving, Owner};
use super::run::{Agent, Exit};
use super::{Delivery, Fact, Launching};

/// Stop allows this long to interrupt the turn, then as long again to confirm the process exited.
pub(super) const STOP_WAIT: Duration = Duration::from_secs(5);

/// Closing a chat or replacing a run allows the adapter to finish reading the last output.
pub(super) const EXIT_WAIT: Duration = Duration::from_secs(30);

/// Nothing of the prompt was written, since the agent had exited.
struct Gone;

#[derive(Clone, Copy)]
struct Given<'a> {
    handoff: &'a Handoff,
    compaction: Option<&'a Compaction>,
}

enum NotGiven {
    Gone,
    Refused(String),
}

impl Given<'_> {
    async fn to(self, process: &dyn AgentProcess) -> Result<(), NotGiven> {
        let Some(Compaction { asked, keeping }) = self.compaction else {
            return process.hand_off(&without_unclaimed(self.handoff, process)).await.map_err(|why| match why {
                NotHandedOff::Gone => NotGiven::Gone,
                NotHandedOff::Unreadable => NotGiven::Refused(why.to_string()),
            });
        };
        let compact = Control::Compact { asked: *asked, keeping: keeping.clone() };
        process
            .control(&compact)
            .await
            .map_err(|why| if process.is_gone() { NotGiven::Gone } else { NotGiven::Refused(error_chain(&why)) })
    }
}

/// An agent that doesn't claim to keep a prompt's context from the person would show it as part of the prompt. Only a
/// running agent says what it claims.
fn without_unclaimed<'a>(handoff: &'a Handoff, process: &dyn AgentProcess) -> Cow<'a, Handoff> {
    if handoff.context.is_none() || process.capabilities().prompts.hidden_context.is_some() {
        return Cow::Borrowed(handoff);
    }
    Cow::Owned(Handoff { context: None, ..handoff.clone() })
}

impl Owner {
    /// A handoff can return before its answer. The main loop keeps listening for that answer.
    pub(super) async fn deliver(&mut self, delivery: Delivery) {
        let Delivery { handoff, compaction, launch } = delivery;
        let giving = Given { handoff: &handoff, compaction: compaction.as_ref() };
        if let Some(process) = self.agent.as_ref().and_then(|agent| agent.process.clone()) {
            if let Ok(()) = self.hand_off(process, giving).await {
                return;
            }
            let run = self.agent.as_ref().map(|a| a.run);
            self.classifying = false;
            self.publish_exit();
            // Exit and Stop can be ready together. Check again before starting a replacement.
            if self.lane.ending(run) {
                self.block(&handoff);
                return;
            }
        }
        if self.gap {
            self.block(&handoff);
            return;
        }
        let started = match self.launch(launch).await {
            Ok(process) => self.hand_off(process, giving).await.map_err(|Gone| "it exited as it started".into()),
            Err(cause) => Err(cause),
        };
        if let Err(cause) = started {
            let prompt = handoff.id.clone();
            let failed = |cause| WorkerEvent::PromptFailed { prompt, failure: PromptFailure::Launch(cause) };
            self.launch_failed(cause, failed).await;
        }
    }

    pub(super) async fn launch(&mut self, mut launch: Launching) -> Result<Arc<dyn AgentProcess>, String> {
        let (said, output) = mpsc::channel(1);
        let going = watch::Sender::default();
        let agent = Agent::starting(&mut launch, output);
        let turn = agent.turns.observe();
        self.agent = Some(agent);
        self.show_execution();
        self.classifying = true;
        if self.gap {
            return Err("the output buffer filled before the agent started".into());
        }
        let started = self.meanwhile(launch.launch.start(said, going, turn)).await;
        let process = started.map_err(|error| error_chain(&error))?;
        if let Some(agent) = &mut self.agent {
            agent.capabilities = Some(Box::new(process.capabilities()));
            agent.pid = Some(process.pid());
            agent.process = Some(Arc::clone(&process));
            agent.warn_if_unheard();
        }
        self.show_execution();
        Ok(process)
    }

    /// The command's failure goes before the idle execution, which could let the hub send the next.
    pub(super) async fn launch_failed(&mut self, mut cause: String, failed: impl FnOnce(String) -> WorkerEvent) {
        self.catch_up().await;
        self.classifying = false;
        if let Some(Exit { stderr_tail, .. }) = self.agent.as_ref().and_then(|agent| agent.exit.as_ref())
            && !stderr_tail.is_empty()
        {
            cause = format!("{cause}\n{}", stderr_tail.join("\n"));
        }
        self.publish(Fact::Event(failed(cause)));
        // A failed launch has no run exit to report.
        self.agent.take_if(|agent| agent.process.is_none());
        self.publish_exit();
        self.show_execution();
    }

    async fn hand_off(&mut self, process: Arc<dyn AgentProcess>, given: Given<'_>) -> Result<(), Gone> {
        let Given { handoff, compaction } = given;
        if self.gap || self.agent.as_ref().is_some_and(|agent| !agent.usable()) {
            self.block(handoff);
            return Ok(());
        }
        self.giving = Some(Giving {
            prompt: handoff.id.clone(),
            compaction: compaction.map(|compaction| compaction.asked),
            unanswered: false,
        });
        self.classifying = true;
        match self.while_heard(given.to(process.as_ref())).await {
            // A reply can arrive even after the adapter stops waiting.
            Some(Ok(())) => {
                self.classifying = false;
                self.publish_exit();
                Ok(())
            }
            None => {
                self.classifying = false;
                self.publish_exit();
                self.interrupted_handoff();
                Ok(())
            }
            Some(Err(NotGiven::Gone)) => {
                self.giving = None;
                if self.sees_exit().await {
                    return Err(Gone);
                }
                // It could still be working, so only a Stop ends it.
                if let Some(agent) = &mut self.agent {
                    agent.overdue = true;
                }
                self.block(handoff);
                Ok(())
            }
            Some(Err(NotGiven::Refused(why))) => {
                self.classifying = false;
                let prompt = handoff.id.clone();
                self.settle(WorkerEvent::PromptFailed { prompt, failure: PromptFailure::Rejected(why) });
                self.publish_exit();
                Ok(())
            }
        }
    }

    /// Whether its adapter was right that it has gone. `false` if that isn't seen in time, once nothing can say so, or
    /// once the chat is being ended, which is then what ends the agent.
    pub(super) async fn sees_exit(&mut self) -> bool {
        let lane = Arc::clone(&self.lane);
        let run = self.agent.as_ref().map(|agent| agent.run);
        let seen = self.read_until(|s| s.gap || s.unheard() || s.agent.as_ref().is_none_or(|a| a.exit.is_some()));
        tokio::select! {
            _ = tokio::time::timeout(EXIT_WAIT, seen) => {},
            () = lane.ending_asked(run) => {},
        }
        self.agent.as_ref().is_none_or(|agent| agent.exit.is_some())
    }

    /// Settles a prompt that no agent was given, since the one it would go to may still be running.
    fn block(&mut self, handoff: &Handoff) {
        self.classifying = false;
        self.settle(WorkerEvent::PromptBlocked { prompt: handoff.id.clone() });
    }

    fn interrupted_handoff(&mut self) {
        self.unsettled("the chat was stopped before the agent said whether it took the prompt".into());
    }

    pub(super) async fn stop(&mut self, request: StopRequest) {
        self.catch_up().await;
        if self.giving.is_some() {
            self.interrupted_handoff();
        }
        let event = match request {
            StopRequest::Work => match self.end(request).await {
                Ok(()) => WorkerEvent::Stopped,
                Err(cause) => WorkerEvent::StopFailed { cause },
            },
            StopRequest::IfIdle(run) | StopRequest::End(run) => {
                let outcome = if self.agent.as_ref().is_none_or(|agent| agent.run != run) {
                    EndRunOutcome::Gone
                } else if matches!(request, StopRequest::IfIdle(_)) && !self.can_switch() {
                    EndRunOutcome::Busy
                } else {
                    self.end(request).await.map_or_else(EndRunOutcome::Failed, |()| EndRunOutcome::Gone)
                };
                WorkerEvent::EndRunCompleted { run, outcome }
            }
        };
        self.lane.finish_stop(request);
        let stopped = event == WorkerEvent::Stopped;
        self.publish(Fact::Event(event));
        if stopped {
            self.gap = false;
        }
    }

    fn can_switch(&self) -> bool {
        !self.gap
            && self.giving.is_none()
            && self.agent.as_ref().is_some_and(|agent| agent.goal.is_none_or(|goal| goal == GoalStatus::Met))
            && self.shown.as_ref().is_some_and(Execution::idle_for_switch)
    }

    /// Closing and overflow already own the current run. Neither owes the hub a command result.
    pub(super) async fn end_current(&mut self) -> Result<(), String> {
        let Some(agent) = &self.agent else { return Ok(()) };
        self.end(StopRequest::End(agent.run)).await
    }

    async fn end(&mut self, request: StopRequest) -> Result<(), String> {
        self.terminating = true;
        self.show_execution();
        let result = match request {
            StopRequest::Work => self.end_work().await,
            StopRequest::End(_) | StopRequest::IfIdle(_) => self.end_process(EXIT_WAIT).await,
        };
        self.terminating = false;
        self.show_execution();
        // A Stop that filled the buffer cannot leave a warm process behind.
        if request == StopRequest::Work && self.gap && result.is_ok() {
            return self.end_process(STOP_WAIT).await;
        }
        result
    }

    /// Cancels the turn first, so its real outcome is recorded. The process ends too unless the agent says in time that
    /// nothing it started is left.
    async fn end_work(&mut self) -> Result<(), String> {
        let Some(agent) = &self.agent else { return Ok(()) };
        let Some(process) = agent.process.clone() else { return Ok(()) };
        // An unanswered prompt can still open a turn, even after a successful cancel.
        if self.gap || self.giving.is_some() || agent.may_start_a_turn || !agent.usable() {
            return self.end_process(STOP_WAIT).await;
        }
        if let Some(cancelled) = self.while_heard(process.control(&Control::Cancel)).await {
            self.catch_up().await;
            if self.agent.as_ref().is_none_or(|agent| cancelled.is_ok() && agent.at_rest()) {
                return Ok(());
            }
        }
        self.end_process(STOP_WAIT).await
    }

    /// Success includes the last output and the exit in the chat's reports.
    async fn end_process(&mut self, within: Duration) -> Result<(), String> {
        let Some(agent) = &mut self.agent else { return Ok(()) };
        let Some(process) = agent.process.clone() else { return Ok(()) };
        // This exit cuts short only what it stops from here on.
        agent.stopped_work = false;
        let exited = async {
            if !self.meanwhile(process.stop()).await {
                self.catch_up().await;
                return self.agent.is_none();
            }
            self.read_until(|s| s.agent.is_none() || s.unheard()).await;
            if let Some(agent) = &mut self.agent {
                // Stop confirmed the exit but the output carrying its details was lost.
                agent.exit = Some(Exit { requested: true, ..Exit::default() });
                self.publish_exit();
            }
            true
        };
        let cause = match tokio::time::timeout(within, exited).await {
            Ok(true) => return Ok(()),
            Ok(false) => "lost track of the agent, so it may still be running".to_owned(),
            Err(_) => format!("couldn't confirm that the agent exited within {} s", within.as_secs()),
        };
        if let Some(agent) = &mut self.agent {
            agent.overdue = true;
        }
        Err(cause)
    }
}
