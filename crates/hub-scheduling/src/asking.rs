//! What the hub asks of a run besides a prompt or Stop. One goes at a time, and most can pass a prompt that waits.

use protocol::capability::Control;
use protocol::capability::approvals::{ApprovalMode, Decision};
use protocol::capability::settings::Settings;
use protocol::client::chat_view::Waiting;
use protocol::model::{ApprovalId, InteractionMode, RunId};
use protocol::prompt::ModelSelection;
use protocol::worker::sessions::{ControlId, Execution, Foreground, Input};
use serde::{Deserialize, Serialize};

use super::decision::{Ended, Facts, Next};
use super::memory::InMemory;

/// Someone waits to hear what came of it, so it's kept only in memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requested {
    pub id: ControlId,
    /// The settings to start an agent with if none is running. `None` goes only to the run it was asked of.
    pub launch: Option<ModelSelection>,
}

/// An approval answered in the chat's log that its agent has yet to hear of. The chat's settings answered it, or the
/// person did while the agent couldn't be reached. It's never a secret answer, since this is saved.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Answered {
    pub run: RunId,
    pub approval: ApprovalId,
    pub decision: Decision,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Question<'a> {
    Requested(&'a Requested),
    /// The run differs from what's saved of the chat. Nobody waits for the answer.
    Due(RunId, Due<'a>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Due<'a> {
    Answer(&'a Answered),
    Mode(ApprovalMode),
    Interaction(InteractionMode),
}

impl Due<'_> {
    pub fn control(self) -> Control {
        match self {
            Self::Answer(Answered { approval, decision, .. }) => {
                Control::Decide { approval: approval.clone(), decision: decision.clone() }
            }
            Self::Mode(mode) => Control::Change(Settings { mode: Some(mode), ..Settings::default() }),
            Self::Interaction(mode) => Control::Interaction { mode },
        }
    }
}

impl<'a> Facts<'a> {
    /// `None` if the next prompt can go first.
    pub(crate) fn control(self) -> Option<Next<'a>> {
        if self.memory.asking.is_some() {
            return Some(Next::Wait(Waiting::Handoff));
        }
        let to_a_run = self.memory.requested.iter().find(|requested| requested.launch.is_none());
        let requested = to_a_run.or_else(|| self.memory.requested.first().filter(|_| !self.gives_way()));
        let Some(requested) = requested else { return self.due() };
        let waiting = match &requested.launch {
            None => self.before_asking(),
            Some(selection) => self.before_launching(requested, selection),
        };
        Some(waiting.map_or(Next::Ask(Question::Requested(requested)), Next::Wait))
    }

    /// A prompt already sent for would find the agent it started busy with something else.
    fn gives_way(self) -> bool {
        self.saved.first_pending().is_some() || self.saved.handoff.is_some()
    }

    fn before_asking(self) -> Option<Waiting> {
        self.behind_the_stream().or_else(|| self.memory.stop_sent.then_some(Waiting::AgentEnding))
    }

    fn before_launching(self, requested: &Requested, selection: &ModelSelection) -> Option<Waiting> {
        if let Some(hold) = self.saved.hold {
            return Some(Waiting::Held(hold));
        }
        if let Some(waiting) = self.before_asking() {
            return Some(waiting);
        }
        let execution = self.saved.execution.as_ref()?;
        if self.saved.ended == Some(Ended::Run) {
            return Some(Waiting::AgentEnding);
        }
        match execution.foreground {
            Foreground::Starting => Some(Waiting::AgentStarting),
            Foreground::Terminating => Some(Waiting::AgentEnding),
            Foreground::Idle | Foreground::Running { .. } | Foreground::WaitingApproval { .. } => {
                let ready = execution.run.is_some() || self.memory.is_prepared_to_ask(&requested.id, selection);
                (!ready).then_some(Waiting::Preparing)
            }
        }
    }

    /// No setting the agent already refused, since it would refuse it again. An answer it refused is no longer owed.
    fn due(self) -> Option<Next<'a>> {
        let (None, Some(execution)) = (self.before_asking(), &self.saved.execution) else { return None };
        let run = self.saved.run().filter(|_| listens(execution))?;
        let claims = run.capabilities.as_ref()?;
        let answers = self.saved.answered.iter().filter(|answered| answered.run == run.id);
        let mode = (run.mode != self.saved.mode).then_some(Due::Mode(self.saved.mode));
        let interaction = self.saved.interaction.mode();
        let interaction = (run.interaction != interaction).then_some(Due::Interaction(interaction));
        let mut due = answers.map(Due::Answer).chain(mode).chain(interaction);
        let due = due.find(|due| {
            let control = due.control();
            let refused = !matches!(due, Due::Answer(_)) && self.memory.turned_down(run.id, &control);
            control.allowed(claims) && !refused
        })?;
        Some(Next::Ask(Question::Due(run.id, due)))
    }
}

/// One the worker has lost track of looks idle and takes nothing.
fn listens(execution: &Execution) -> bool {
    match execution.foreground {
        Foreground::Idle => execution.input == Input::Ready,
        Foreground::Running { .. } | Foreground::WaitingApproval { .. } => true,
        Foreground::Starting | Foreground::Terminating => false,
    }
}

impl InMemory {
    pub fn request(&mut self, requested: Requested) {
        self.requested.push(requested);
    }

    /// The worker can still have it, and its outcome is recorded as any other's.
    pub fn forget(&mut self, id: &ControlId) {
        self.requested.retain(|requested| requested.id != *id);
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::Capabilities;
    use protocol::capability::settings::{LiveChanges, Takes};
    use protocol::fixtures::deny;
    use protocol::worker::sessions::{ControlOutcome, Intent, WorkerEvent};

    use super::*;
    use crate::deciding::{chat, pending};
    use crate::testing::{busy, claude, idle, run, running};
    use crate::{Agents, PreparedFor, SavedSession, SentCommand, Stream, ToPrepare};

    const SOURCE: rrpc::SourceId = rrpc::SourceId { source: [1; 16], generation: [1; 16] };

    fn next<T>(saved: &SavedSession, memory: &InMemory, read: impl FnOnce(Facts<'_>) -> T) -> T {
        let agents = Agents::new([claude()].into());
        read(Facts { saved, memory, agents: &agents, stream: Stream::CaughtUp })
    }

    fn asks(launch: Option<ModelSelection>) -> InMemory {
        let mut memory = InMemory::default();
        memory.request(Requested { id: "c".into(), launch });
        memory
    }

    #[test]
    fn an_answer_passes_the_prompt_waiting_for_it_and_a_launch_doesnt() {
        let approval = Execution { foreground: Foreground::WaitingApproval { turn: None }, ..busy() };
        let mut saved = chat(run().selection.agent, approval);
        saved.queue.push(pending(Intent::Immediate));
        saved.handoff = Some("a".into());
        let answer = asks(None);
        next(&saved, &answer, |facts| {
            assert!(matches!(facts.next(), Next::Ask(Question::Requested(asked)) if asked.launch.is_none()));
        });
        let launch = asks(Some(run().selection));
        next(&saved, &launch, |facts| assert_eq!(facts.next(), Next::Wait(Waiting::Handoff)));
    }

    #[test]
    fn a_launch_waits_to_be_prepared_and_goes_before_the_queue() {
        let mut saved = chat(run().selection.agent, Execution::without_an_agent());
        let mut memory = asks(Some(run().selection));
        next(&saved, &memory, |facts| {
            assert_eq!(facts.next(), Next::Wait(Waiting::Preparing));
            assert_eq!(facts.to_prepare(), Some(ToPrepare::Control(&"c".into(), &run().selection)));
        });
        memory.prepared(PreparedFor::Control("c".into()), run().selection);
        next(&saved, &memory, |facts| assert!(matches!(facts.next(), Next::Ask(Question::Requested(_)))));
        saved.hold = Some(protocol::client::chat_view::Hold::SetupRunning);
        let held = Next::Wait(Waiting::Held(protocol::client::chat_view::Hold::SetupRunning));
        next(&saved, &memory, |facts| assert_eq!(facts.next(), held));
    }

    #[test]
    fn an_ask_with_no_outcome_holds_the_rest_and_only_the_workers_word_settles_it() {
        let mut saved = chat(run().selection.agent, idle());
        saved.queue.push(pending(Intent::Immediate));
        let mut memory = asks(None);
        memory.sent(&SentCommand::Control("c".into()));
        let waits = |memory: &InMemory| next(&saved, memory, |facts| facts.next() == Next::Wait(Waiting::Handoff));
        assert!(waits(&memory));
        memory.disconnected();
        memory.forget(&"c".into());
        assert!(!waits(&memory));
        memory.learned(SOURCE, &WorkerEvent::Outstanding { prompt: None, stop: false, control: Some("c".into()) });
        assert!(waits(&memory), "the worker still has it");
        next(&saved, &memory, |facts| assert!(facts.may_be_running()));
        let (id, run) = ("c".into(), run().id);
        memory
            .learned(SOURCE, &WorkerEvent::ControlCompleted { id, run, control: None, outcome: ControlOutcome::Gone });
        assert!(!waits(&memory));
    }

    #[test]
    fn a_run_is_told_what_it_missed_once_and_only_what_it_can_take() {
        let mut execution = running();
        let claims = execution.run.as_mut().unwrap().capabilities.as_mut().unwrap();
        claims.settings.live_changes = Some(LiveChanges { mode: Some(Takes::Now), ..LiveChanges::default() });
        let mut saved = chat(run().selection.agent, execution);
        saved.mode = protocol::fixtures::plan_mode();
        let answered = |run, approval: &str| Answered { run, approval: approval.into(), decision: deny(None) };
        saved.answered = vec![answered(run().id, "ls"), answered(RunId::new(9), "old")];
        let mut memory = InMemory::default();
        let due = |saved: &SavedSession, memory: &InMemory| {
            next(saved, memory, |facts| match facts.next() {
                Next::Ask(Question::Due(_, due)) => Some(due.control()),
                Next::Nothing => None,
                other @ (Next::Wait(_) | Next::Offer(_) | Next::Stop(_) | Next::Ask(_)) => panic!("{other:?}"),
            })
        };
        assert_eq!(due(&saved, &memory), Some(Due::Answer(&saved.answered[0]).control()));
        saved.answered.remove(0);
        let mode = Due::Mode(saved.mode).control();
        assert_eq!(due(&saved, &memory), Some(mode.clone()));

        let outcome = ControlOutcome::Refused("no".into());
        let control = Some(Box::new(mode));
        memory.learned(SOURCE, &WorkerEvent::ControlCompleted { id: "m".into(), run: run().id, control, outcome });
        assert_eq!(due(&saved, &memory), None, "it would refuse that again");

        saved.execution.as_mut().unwrap().run.as_mut().unwrap().id = RunId::new(2);
        assert!(due(&saved, &memory).is_some(), "another run may take it");
        saved.execution.as_mut().unwrap().run.as_mut().unwrap().capabilities = Some(Capabilities::default());
        assert_eq!(due(&saved, &memory), None, "it can't");
    }
}
