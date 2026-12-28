//! Asking one thing of an agent besides a prompt or a Stop.

use std::sync::Arc;

use agents::{AgentError, AgentProcess};
use protocol::capability::Control;
use protocol::capability::turns::Capability::Goals;
use protocol::client::error_chain;
use protocol::worker::sessions::{ControlOutcome, WorkerEvent};

use super::lane::{Asked, Question};
use super::owner::Owner;
use super::run::Agent;
use super::{Fact, Launching};

/// Nothing was asked of the run, since it had exited.
struct Gone;

impl Owner {
    pub(super) async fn control(&mut self, asked: Asked) {
        let Asked { id, run, launch, question, repeated } = asked;
        let completed = |run, outcome| WorkerEvent::ControlCompleted { id, run, control: repeated, outcome };
        let known = self.agent.as_ref().is_some_and(|agent| agent.run == run);
        if known && let Ok(outcome) = self.ask(question.as_ref()).await {
            return self.completed(completed(run, outcome)).await;
        }
        match launch {
            Some(launch) if self.agent.is_none() && !self.gap && !self.lane.ending(Some(run)) => {
                let run = launch.launch.run;
                match self.launch_to_ask(launch, question.as_ref()).await {
                    Ok(outcome) => self.completed(completed(run, outcome)).await,
                    Err(cause) => {
                        self.launch_failed(cause, |cause| completed(run, ControlOutcome::Refused(cause))).await;
                    }
                }
            }
            _ => self.completed(completed(run, ControlOutcome::Gone)).await,
        }
    }

    async fn launch_to_ask(
        &mut self,
        launch: Launching,
        question: Option<&Question>,
    ) -> Result<ControlOutcome, String> {
        self.launch(launch).await?;
        let asked = self.ask(question).await;
        // It has to be said to have started before it can be said to have exited.
        self.classifying = false;
        match asked {
            Ok(outcome) if self.agent.as_ref().is_some_and(|agent| agent.exit.is_none()) => Ok(outcome),
            Ok(_) | Err(Gone) => Err("it exited as it started".into()),
        }
    }

    /// Asks the current agent, and nothing at all if there's no question.
    async fn ask(&mut self, question: Option<&Question>) -> Result<ControlOutcome, Gone> {
        let Some(agent) = &self.agent else { return Err(Gone) };
        let (Some(process), true, false) = (agent.process.clone(), agent.usable(), self.gap) else {
            return Ok(ControlOutcome::Gone);
        };
        let Some(question) = question else { return Ok(ControlOutcome::Done) };
        let outcome = match self.while_heard(ask(process, question)).await {
            None => ControlOutcome::Unconfirmed("the chat was stopped before the agent answered".into()),
            Some(Ok(())) => ControlOutcome::Done,
            Some(Err(AgentError::Exited)) => {
                if self.sees_exit().await {
                    return Err(Gone);
                }
                if let Some(agent) = &mut self.agent {
                    agent.overdue = true;
                }
                return Ok(ControlOutcome::Gone);
            }
            Some(Err(AgentError::AfterTheTurn)) => ControlOutcome::AfterTheTurn,
            Some(Err(why @ (AgentError::NoAnswer | AgentError::Failed(_) | AgentError::Write(_)))) => {
                ControlOutcome::Unconfirmed(error_chain(&why))
            }
            Some(Err(why)) => ControlOutcome::Refused(error_chain(&why)),
        };
        if let Some(agent) = &mut self.agent {
            agent.asked(&question.control, &outcome);
        }
        Ok(outcome)
    }

    /// What the agent said before it answered comes first, so the hub reads a goal before it sends the next prompt.
    async fn completed(&mut self, event: WorkerEvent) {
        self.catch_up().await;
        if let Some(agent) = &mut self.agent
            && self.giving.is_none()
        {
            agent.opened();
        }
        self.publish_exit();
        self.show_execution();
        self.publish(Fact::Event(event));
    }
}

async fn ask(process: Arc<dyn AgentProcess>, question: &Question) -> Result<(), AgentError> {
    let Question { control, tool_servers } = question;
    match tool_servers {
        Some(servers) if control.allowed(&process.capabilities()) => process.set_tool_servers(servers.clone()).await,
        _ => process.control(control).await,
    }
}

impl Agent {
    fn asked(&mut self, control: &Control, outcome: &ControlOutcome) {
        // A goal can have started a turn that the agent has yet to report.
        self.may_start_a_turn |=
            matches!(outcome, ControlOutcome::Unconfirmed(_)) || control.needs().contains(&Goals.into());
        if let Control::Interaction { mode } = control {
            self.interaction = *mode;
        }
        if let Control::Change(settings) = control
            && let Some(mode) = settings.mode
            && *outcome == ControlOutcome::Done
        {
            self.mode = mode;
        }
    }
}
