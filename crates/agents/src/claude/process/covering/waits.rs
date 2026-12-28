use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::capability::Report;
use protocol::capability::output::{CoverLine, CoverWait};
use protocol::event::{ContentBlock, EventBody};
use protocol::model::{ClientMessageId, InteractionMode};
use protocol::tail::{BlockKind, DeltaChange, StreamDelta};
use tokio::sync::mpsc;
use tracing::Instrument as _;

use super::super::Shared;
use super::lately::Lately;
use super::stand_in::{StandIn, Starting};
use crate::{AgentOutput, HandoffOutcome};

/// How long a busy agent, and one only thinking about what was said, has to answer before its line is said, as the
/// spec's cover-line rule says.
pub(super) const BUSY: Duration = Duration::from_millis(1_000);
pub(super) const THINKING: Duration = Duration::from_millis(2_500);

struct Wait {
    number: CoverWait,
    prompt: ClientMessageId,
    /// Until the CLI takes it, a turn ending is the end of the turn before, since one sent mid-turn is taken only once
    /// that turn ends.
    taken: bool,
    said: bool,
}

#[derive(Default)]
struct State {
    lately: Lately,
    on: bool,
    gone: bool,
    open: Option<Wait>,
    opened: u32,
}

impl State {
    fn close(&mut self) -> Option<Report> {
        let wait = self.open.take()?;
        wait.said.then_some(Report::Covered { wait: wait.number })
    }
}

pub(in super::super) struct Covering {
    state: Mutex<State>,
    /// Held while a line is checked and sent, and while each of the agent's output is taken in and sent on, so a line
    /// is sent before the words that answer what it covers, or not at all.
    pub(in super::super) saying: tokio::sync::Mutex<()>,
    stand_in: Mutex<StandIn>,
    /// Held weakly, so the output ends when the agent's supervisor lets go of it, whatever a line waiting holds.
    output: mpsc::WeakSender<AgentOutput>,
}

impl Covering {
    pub(in super::super) fn new(starting: Starting, mode: InteractionMode, output: &mpsc::Sender<AgentOutput>) -> Self {
        let covering = Self {
            state: Mutex::new(State::default()),
            saying: tokio::sync::Mutex::new(()),
            stand_in: Mutex::new(StandIn::new(starting)),
            output: output.downgrade(),
        };
        covering.turned(mode);
        covering
    }

    pub(in super::super) async fn mode(shared: &Shared, mode: InteractionMode) {
        if let Some(closed) = shared.covering.turned(mode) {
            shared.covering.say(shared, closed).await;
        }
    }

    async fn say(&self, shared: &Shared, report: Report) {
        let _saying = self.saying.lock().await;
        if let Some(output) = self.output.upgrade() {
            super::super::output::send_on(shared, &output, AgentOutput::Report(report)).await;
        }
    }

    pub(super) fn turned(&self, mode: InteractionMode) -> Option<Report> {
        let on = mode == InteractionMode::Conversation;
        let closed = {
            let mut state = self.state.lock();
            if state.gone {
                return None;
            }
            state.on = on;
            if on { None } else { state.close() }
        };
        let mut stand_in = self.stand_in.lock();
        if on {
            stand_in.warm();
        } else {
            stand_in.stop();
        }
        closed
    }

    pub(in super::super) fn stop(&self) {
        let mut state = self.state.lock();
        state.gone = true;
        state.on = false;
        self.stand_in.lock().stop();
    }

    /// Takes `output` in, for a caller holding `saying`, before `output` is sent on. The closing it returns goes after
    /// `output`.
    pub(in super::super) fn took_in(&self, output: &AgentOutput) -> Option<Report> {
        let mut state = self.state.lock();
        let answers = match output {
            AgentOutput::Event { body, .. } => {
                state.lately.heard(body);
                answers(body, state.open.as_ref())
            }
            AgentOutput::Delta(delta) => writes_words(delta) && state.open.as_ref().is_some_and(|wait| wait.taken),
            AgentOutput::Retrying(_)
            | AgentOutput::Report(_)
            | AgentOutput::Execution(_)
            | AgentOutput::Exited { .. } => false,
        };
        if answers { state.close() } else { None }
    }

    /// Takes in what came of `prompt`, as [`Self::took_in`] does with the agent's output.
    pub(in super::super) fn settled(&self, prompt: &ClientMessageId, outcome: &HandoffOutcome) -> Option<Report> {
        let mut state = self.state.lock();
        let same_prompt = state.open.as_ref().is_some_and(|wait| wait.prompt == *prompt);
        match outcome {
            HandoffOutcome::Accepted { .. } => {
                state.lately.in_turn = true;
                if let Some(wait) = state.open.as_mut().filter(|_| same_prompt) {
                    wait.taken = true;
                }
                None
            }
            HandoffOutcome::Blocked | HandoffOutcome::Rejected { .. } if same_prompt => state.close(),
            HandoffOutcome::Blocked | HandoffOutcome::Rejected { .. } | HandoffOutcome::Unknown { .. } => None,
        }
    }

    pub(in super::super) fn sent(shared: &Arc<Shared>, prompt: &ClientMessageId, text: &str, spoken: bool) {
        let Some((number, asked, wait, closed)) = shared.covering.opening(prompt, text, spoken) else { return };
        let shared = shared.clone();
        let span = shared.run.span();
        tokio::spawn(
            async move {
                let due = tokio::time::Instant::now() + wait;
                if let Some(closed) = closed {
                    shared.covering.say(&shared, closed).await;
                }
                let line = StandIn::line(&shared.covering.stand_in, asked).await;
                #[expect(clippy::disallowed_methods, reason = "the agent's time to answer before its line is said")]
                tokio::time::sleep_until(due).await;
                let Some(text) = line else { return };
                let _saying = shared.covering.saying.lock().await;
                if let Some(said) = shared.covering.unanswered(number, text)
                    && let Some(output) = shared.covering.output.upgrade()
                {
                    super::super::output::send_on(&shared, &output, AgentOutput::Report(said)).await;
                }
            }
            .instrument(span),
        );
    }

    /// Returns the new wait's number, what to ask the stand-in, how long the agent has to answer, and the closing of
    /// the wait it replaced.
    pub(super) fn opening(
        &self,
        prompt: &ClientMessageId,
        text: &str,
        spoken: bool,
    ) -> Option<(CoverWait, String, Duration, Option<Report>)> {
        let mut state = self.state.lock();
        let covered = spoken && state.on && !state.gone;
        let asking = covered.then(|| (state.lately.asking(text), if state.lately.in_turn { BUSY } else { THINKING }));
        state.lately.said_to(text);
        let (asked, wait) = asking?;
        let closed = state.close();
        state.opened += 1;
        let number = CoverWait(state.opened);
        state.open = Some(Wait { number, prompt: prompt.clone(), taken: false, said: false });
        Some((number, asked, wait, closed))
    }

    /// The first cover line of wait `number`, saying `text`, if that wait is still open and hasn't said one. For a
    /// caller holding `saying`, which sends it before anything else.
    pub(super) fn unanswered(&self, number: CoverWait, text: String) -> Option<Report> {
        let mut state = self.state.lock();
        // Turning the mode off closes it, so one still open is in the mode.
        let wait = state.open.as_mut().filter(|wait| wait.number == number && !wait.said)?;
        wait.said = true;
        Some(Report::Covering(CoverLine { wait: number, number: 1, text }))
    }
}

/// Words written before the agent took the prompt are of what it was busy with, since the CLI takes something said
/// mid-turn only at its next request to the model. Thinking, calls and a subagent's words don't end it either.
fn answers(body: &EventBody, open: Option<&Wait>) -> bool {
    let Some(open) = open else { return false };
    let wrote = matches!(body, EventBody::Assistant { subagent: None, blocks, .. }
        if blocks.iter().any(|block| matches!(block, ContentBlock::Text { .. })));
    open.taken && (wrote || matches!(body, EventBody::TurnEnded { .. }))
}

fn writes_words(delta: &StreamDelta) -> bool {
    let words =
        matches!(delta.change, DeltaChange::Text { .. } | DeltaChange::BlockStart { kind: BlockKind::Text, .. });
    delta.subagent.is_none() && words
}
