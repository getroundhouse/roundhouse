//! Turning what the agent says into facts, in the order it said it.

use agent_interface::{AgentOutput, HandoffOutcome};
use protocol::capability::Report;
use protocol::event::EventBody;
use protocol::model::{ClientMessageId, RunId};
use protocol::worker::executions::{
    AgentRun, Execution, Foreground, Input, LiveChange, PromptFailure, RunExit, TurnEnd, TurnId, WorkerEvent,
};

use super::Fact;
use super::owner::{Giving, Owner};
use super::run::Exit;

impl Owner {
    /// `None` once the agent's output has ended.
    pub(super) fn heard(&mut self, output: Option<AgentOutput>) {
        let Some(agent) = &mut self.agent else { return };
        let run = agent.run;
        match output {
            None => {
                agent.turns.revoke();
                agent.output = None;
                agent.warn_if_unheard();
            }
            Some(AgentOutput::Exited { code, signal, stderr_tail, requested }) => {
                agent.turns.revoke();
                agent.exit = Some(Exit { requested, code, signal, stderr_tail });
            }
            Some(AgentOutput::Execution(report)) => {
                if let Some((prompt, outcome)) = agent.turns.report(report) {
                    self.settled(prompt, outcome);
                    return;
                }
                if agent.turns.active() {
                    agent.stopped_work = false;
                }
                self.show_execution();
            }
            Some(AgentOutput::Event { body: body @ EventBody::TurnEnded { .. }, .. }) => {
                let number = agent.turns.finish();
                if let Some(shown) = &mut self.shown {
                    shown.finish_turn();
                }
                if let Some(end) = turn_end(body) {
                    self.publish(Fact::Event(WorkerEvent::TurnEnded {
                        turn: TurnId { run, number },
                        end: Box::new(end),
                    }));
                }
            }
            Some(AgentOutput::Delta(delta)) => self.publish(Fact::Live { run, change: LiveChange::Wrote(delta) }),
            Some(AgentOutput::Retrying(retrying)) => {
                self.publish(Fact::Live { run, change: LiveChange::Retrying(retrying) });
            }
            Some(AgentOutput::Report(Report::Covering(line))) => {
                self.publish(Fact::Live { run, change: LiveChange::Covering(line) });
            }
            Some(AgentOutput::Report(Report::Covered { wait })) => {
                self.publish(Fact::Live { run, change: LiveChange::Covered(wait) });
            }
            Some(said @ (AgentOutput::Event { .. } | AgentOutput::Report(_))) => self.said(run, said),
        }
        if !self.classifying {
            self.publish_exit();
        }
    }

    fn said(&mut self, run: RunId, said: AgentOutput) {
        if let Some(agent) = &mut self.agent {
            if let AgentOutput::Event { body: EventBody::AgentTasks { tasks, stopped }, .. } = &said {
                agent.now_lists(tasks, stopped);
            } else if let AgentOutput::Event { body: EventBody::AgentMode { mode, .. }, .. } = &said {
                agent.mode = *mode;
            } else if let AgentOutput::Report(Report::Goal { goal }) = &said {
                agent.goal = goal.as_ref().map(|goal| goal.status);
            }
        }
        let compaction = self.compaction_answer(run, &said);
        self.publish(Fact::Said { run, output: Box::new(said) });
        match compaction {
            Some(answer) => self.settle(answer),
            None => self.show_execution(),
        }
    }

    /// An agent answers a compaction as it does a prompt that the log names, rather than with a handoff.
    fn compaction_answer(&self, run: RunId, said: &AgentOutput) -> Option<WorkerEvent> {
        let giving = self.giving.as_ref()?;
        let AgentOutput::Event { body, .. } = said else { return None };
        let prompt = giving.prompt.clone();
        if let EventBody::PromptTaken { prompt: seq } = body
            && giving.compaction == Some(*seq)
        {
            return Some(WorkerEvent::PromptAccepted { prompt, run });
        }
        if let EventBody::PromptDropped { prompt: seq } = body
            && giving.compaction == Some(*seq)
        {
            let failure = PromptFailure::Rejected("the agent dropped the compaction before it began".into());
            return Some(WorkerEvent::PromptFailed { prompt, failure });
        }
        None
    }

    fn settled(&mut self, prompt: ClientMessageId, outcome: HandoffOutcome) {
        let (Some(giving), Some(agent)) = (&self.giving, &self.agent) else { return };
        if giving.prompt != prompt {
            return;
        }
        let run = agent.run;
        let event = match outcome {
            HandoffOutcome::Unknown { why } => {
                self.unsettled(why);
                return;
            }
            HandoffOutcome::Accepted => WorkerEvent::PromptAccepted { prompt, run },
            HandoffOutcome::Blocked => WorkerEvent::PromptBlocked { prompt },
            HandoffOutcome::Rejected { why } => {
                WorkerEvent::PromptFailed { prompt, failure: PromptFailure::Rejected(why) }
            }
        };
        self.settle(event);
    }

    /// Lets a Stop go while the prompt in flight has no answer. A late one can still settle it.
    pub(super) fn unsettled(&mut self, cause: String) {
        let (Some(giving), Some(agent)) = (&mut self.giving, &self.agent) else { return };
        if !giving.unanswered {
            giving.unanswered = true;
            let (prompt, run) = (giving.prompt.clone(), agent.run);
            self.publish(Fact::PromptUnsettled { prompt, run, cause });
        }
    }

    /// Ends the handoff in flight with `event`, which its reader can answer with another prompt at once.
    pub(super) fn settle(&mut self, event: WorkerEvent) {
        self.giving = None;
        if let Some(agent) = &mut self.agent {
            agent.turns.opened();
        }
        self.show_execution();
        self.publish(Fact::Event(event));
    }

    /// Publishes the agent's exit, or that it can't be heard any more. Once all the agent said has been published, so
    /// anything it said of a prompt comes first.
    pub(super) fn publish_exit(&mut self) {
        if self.unheard() {
            // It may still be running, so it could yet act on the prompt.
            self.unsettled("the agent's output ended without saying whether it took the prompt".into());
            self.show_execution();
            return;
        }
        let during_a_turn = self.agent.as_ref().is_some_and(|agent| agent.turns.active());
        // Its output closes only once all this is published, which tells whoever waits on that.
        let Some(mut agent) = self.agent.take_if(|agent| agent.exit.is_some()) else { return };
        let (run, Some(exit)) = (agent.run, agent.exit.take()) else { return };
        let Exit { requested, code, signal, stderr_tail } = exit;
        let exit = RunExit { code, signal, stderr_tail, stopped_work: agent.stopped_work };
        self.publish(Fact::Event(WorkerEvent::RunExited { run, requested, during_a_turn, exit }));
        if let Some(Giving { prompt, .. }) = self.giving.take() {
            let cause = if requested {
                "the agent was ended before it said whether it took the prompt"
            } else {
                "the agent exited without saying whether it took the prompt"
            };
            self.publish(Fact::Event(WorkerEvent::PromptFailed {
                prompt,
                failure: PromptFailure::Unconfirmed(cause.into()),
            }));
        }
        self.show_execution();
    }

    /// Publishes the execution if it has changed.
    pub(super) fn show_execution(&mut self) {
        let now = self.execution();
        if self.shown.as_ref() != Some(&now) {
            self.shown = Some(now.clone());
            self.publish(Fact::Event(WorkerEvent::ExecutionChanged(Box::new(now))));
        }
    }

    fn execution(&self) -> Execution {
        let Some(agent) = &self.agent else { return Execution::without_an_agent() };
        let foreground = if self.terminating {
            Foreground::Terminating { turn: agent.turns.current() }
        } else if agent.process.is_none() && !agent.turns.active() {
            Foreground::Starting
        } else {
            agent.turns.foreground()
        };
        let ready = agent.turns.takes_input()
            && agent.process.is_some()
            && !self.terminating
            && !self.gap
            && agent.exit.is_none()
            && agent.usable();
        Execution {
            run: Some(AgentRun {
                id: agent.run,
                selection: agent.turns.selection.clone(),
                capabilities: agent.capabilities.as_deref().cloned(),
                mode: agent.mode,
                interaction: agent.interaction,
                pid: agent.pid,
            }),
            foreground,
            input: if ready { Input::Ready } else { Input::Unavailable },
            tasks: agent.tasks.clone(),
        }
    }
}

/// `None` for anything but the end of a turn.
fn turn_end(body: EventBody) -> Option<TurnEnd> {
    let EventBody::TurnEnded {
        outcome,
        result,
        errors,
        duration_ms,
        cost_usd,
        num_turns,
        models,
        tokens,
        only_compacted,
        request_failed,
        // The hub adds these.
        started_at_ms: _,
        reroutes: _,
        reply: _,
    } = body
    else {
        return None;
    };
    Some(TurnEnd {
        outcome,
        errors,
        result,
        duration_ms,
        cost_usd,
        num_turns,
        models,
        tokens,
        only_compacted,
        request_failed,
    })
}
