use parking_lot::Mutex;
use protocol::event::ChatEvent;
use protocol::model::{RunId, Seq, SpokenThrough, SubagentId};
use protocol::tail::{StreamDelta, Tail, TailMessage};
use protocol::worker::executions::{LiveChange, LiveOutput, LiveUpdate};
use tokio::sync::watch;

/// What a chat's readers follow: how far its log goes, and what its agent is writing past that. It decides nothing.
/// The chat's owner writes it, once what it says is committed.
pub(crate) struct Transcript {
    state: Mutex<State>,
    /// Readers that sample current writing need only a wake, even after a burst of deltas.
    changes: Mutex<Option<watch::Sender<()>>>,
}

struct State {
    last_seq: Seq,
    /// Only its current run's output counts, so a replaced agent's can't appear beside its replacement's.
    run: Option<RunId>,
    tail: Tail,
    /// Cover lines are said only while someone listens.
    conversing: bool,
}

/// The chat as its last commit left it.
pub(crate) struct Now {
    pub through: Seq,
    pub run: Option<RunId>,
    pub conversing: bool,
}

impl Transcript {
    /// `tail` is what the log says of the run under way, as [`Tail::on_event`] reads it.
    pub(crate) fn new(last_seq: Seq, tail: Tail) -> Self {
        let state = State { last_seq, run: None, tail, conversing: false };
        Self { state: Mutex::new(state), changes: Mutex::new(Some(watch::channel(()).0)) }
    }

    /// `events` in the log's order. The log can go further, since another chat's commit can write to this one's,
    /// though nothing that ends what the agent is writing. Showing the same commit twice changes nothing.
    pub(crate) fn committed<'a>(&self, events: impl IntoIterator<Item = &'a ChatEvent>, now: &Now) {
        self.change(|state| {
            let before = state.last_seq;
            state.run = now.run;
            state.conversing = now.conversing;
            for event in events {
                if event.seq > state.last_seq {
                    state.tail.on_event(event.seq, event.run, &event.body);
                    state.last_seq = event.seq;
                }
            }
            state.last_seq = state.last_seq.max(now.through);
            let uncovered = !now.conversing && state.tail.uncover();
            uncovered || state.last_seq > before
        });
    }

    /// Takes the place of what was being written. Which subagents carry on in the background is the log's to say.
    pub(crate) fn replace(&self, output: LiveOutput) {
        self.change(|state| {
            if output.run != state.run {
                return false;
            }
            let LiveOutput { run, messages, retrying, covering } = output;
            let covering = covering.filter(|_| state.conversing).map(Box::new);
            let messages: Vec<_> = messages.into_iter().map(|message| TailMessage { run, ..message }).collect();
            let same =
                state.tail.messages == messages && state.tail.retrying == retrying && state.tail.covering == covering;
            state.tail = Tail { messages, retrying, covering, ..std::mem::take(&mut state.tail) };
            !same
        });
    }

    pub(crate) fn live(&self, LiveUpdate { run, change }: LiveUpdate) {
        self.change(|state| {
            if state.run != Some(run) {
                return false;
            }
            match change {
                LiveChange::Wrote(delta) => {
                    let delta = StreamDelta { run: Some(run), ..delta };
                    state.tail.apply(&delta);
                }
                LiveChange::Retrying(retrying) => state.tail.retrying(run, retrying),
                LiveChange::Covering(line) if state.conversing => state.tail.covering(run, line),
                LiveChange::Covering(_) => return false,
                LiveChange::Covered(wait) => {
                    let before = state.tail.covering.is_some();
                    state.tail.covered(run, wait);
                    if !before || state.tail.covering.is_some() {
                        return false;
                    }
                }
            }
            true
        });
    }

    /// Called after every change, whether or not this one moved.
    pub(crate) fn speaking(&self, through: Option<SpokenThrough>) {
        self.change(|state| {
            let moved = state.tail.speaking != through;
            state.tail.speaking = through;
            moved
        });
    }

    pub(crate) fn last_seq(&self) -> Seq {
        self.state.lock().last_seq
    }

    /// A new turn can clear Retry without adding an event.
    pub(crate) fn turn_started(&self) {
        self.wake();
    }

    /// Only deletion ends the readers. A closed chat still has a transcript.
    pub(crate) fn deleted(&self) {
        self.changes.lock().take();
    }

    fn wake(&self) {
        if let Some(changes) = &*self.changes.lock() {
            changes.send_replace(());
        }
    }

    pub(crate) fn changes(&self) -> watch::Receiver<()> {
        self.changes.lock().as_ref().map_or_else(|| watch::channel(()).1, watch::Sender::subscribe)
    }

    /// `None` for the agent itself. Without its messages it still says what else the agent is doing.
    pub(crate) fn writing(&self, child: Option<&SubagentId>, messages: bool) -> (Seq, Tail) {
        let state = self.state.lock();
        let mut tail = state.tail.of(child);
        if !messages {
            tail.messages.clear();
        }
        if child.is_none() {
            tail.in_background.clone_from(&state.tail.in_background);
        }
        (state.last_seq, tail)
    }

    fn change(&self, change: impl FnOnce(&mut State) -> bool) {
        if change(&mut self.state.lock()) {
            self.wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::output::{CoverLine, CoverWait};
    use protocol::event::EventBody;
    use protocol::fixtures;
    use protocol::tail::DeltaChange;

    use super::*;

    const RUN: RunId = RunId::new(2);

    fn wrote(run: RunId, message: &str) -> LiveUpdate {
        let change = DeltaChange::Text { index: 0, text: "Found".into() };
        let delta = StreamDelta { run: None, message_id: message.into(), subagent: None, change };
        LiveUpdate { run, change: LiveChange::Wrote(delta) }
    }

    fn event(seq: u64, run: Option<RunId>, body: EventBody) -> ChatEvent {
        ChatEvent { run, ..fixtures::event(Seq::new(seq), body) }
    }

    fn now(through: u64, run: Option<RunId>, conversing: bool) -> Now {
        Now { through: Seq::new(through), run, conversing }
    }

    fn written(transcript: &Transcript) -> Vec<String> {
        let (_, tail) = transcript.writing(None, true);
        tail.messages.iter().map(|message| message.message_id.to_string()).collect()
    }

    #[test]
    fn deletion_ends_existing_and_racing_subscriptions() {
        let transcript = Transcript::new(Seq::new(0), Tail::default());
        let readers = [transcript.changes(), transcript.changes()];
        transcript.committed([], &now(1, None, false));
        assert!(readers.iter().all(|reader| reader.has_changed().unwrap()));
        transcript.deleted();
        assert!(readers.iter().all(|reader| reader.has_changed().is_err()));
        assert!(transcript.changes().has_changed().is_err());
    }

    #[test]
    fn only_the_current_runs_output_shows_until_the_log_has_it() {
        let transcript = Transcript::new(Seq::new(3), Tail::default());
        let mut changes = transcript.changes();
        transcript.live(wrote(RUN, "early"));
        assert!(!changes.has_changed().unwrap(), "no run is under way");

        transcript.committed([], &now(3, Some(RUN), false));
        assert!(!changes.has_changed().unwrap(), "nothing to read yet");
        transcript.live(wrote(RUN, "m"));
        transcript.live(wrote(RunId::new(1), "replaced"));
        assert_eq!(written(&transcript), ["m"]);
        assert!(changes.has_changed().unwrap());
        changes.mark_unchanged();

        let said = EventBody::Assistant {
            message_id: Some("m".into()),
            subagent: None,
            model: None,
            blocks: Vec::new(),
            first_index: None,
        };
        transcript.committed([&event(4, Some(RUN), said)], &now(4, Some(RUN), false));
        assert_eq!((transcript.last_seq(), written(&transcript)), (Seq::new(4), Vec::new()));
        assert!(changes.has_changed().unwrap());
    }

    #[test]
    fn a_fresh_copy_replaces_the_writing_and_keeps_what_the_log_says() {
        let mut tail = Tail::default();
        tail.on_event(Seq::new(1), Some(RUN), &fixtures::subagent_started("child", true));
        let transcript = Transcript::new(Seq::new(1), tail);
        transcript.committed([], &now(1, Some(RUN), false));
        transcript.live(wrote(RUN, "stale"));
        let message = TailMessage { run: None, message_id: "fresh".into(), subagent: None, blocks: Vec::new() };
        transcript.replace(LiveOutput { run: Some(RUN), messages: vec![message], ..LiveOutput::default() });
        assert_eq!(written(&transcript), ["fresh"]);
        assert_eq!(transcript.writing(None, false).1.in_background.len(), 1);

        transcript.replace(LiveOutput { run: Some(RunId::new(1)), ..LiveOutput::default() });
        assert_eq!(written(&transcript), ["fresh"], "another run's");
    }

    #[test]
    fn a_cover_line_shows_only_in_a_conversation_and_until_its_wait_ends() {
        let transcript = Transcript::new(Seq::FIRST, Tail::default());
        transcript.committed([], &now(1, Some(RUN), false));
        let line = CoverLine { wait: CoverWait(1), number: 1, text: "Hold on.".into() };
        let covering = LiveUpdate { run: RUN, change: LiveChange::Covering(line) };
        let covered = |wait| LiveUpdate { run: RUN, change: LiveChange::Covered(CoverWait(wait)) };
        let shows = || transcript.writing(None, false).1.covering.is_some();
        transcript.live(covering.clone());
        assert!(!shows(), "nobody listens");

        transcript.committed([], &now(1, Some(RUN), true));
        transcript.live(covering.clone());
        transcript.live(covered(0));
        assert!(shows());
        transcript.live(covered(1));
        assert!(!shows());

        transcript.live(covering);
        transcript.committed([], &now(1, Some(RUN), false));
        assert!(!shows());
    }

    #[test]
    fn a_repeated_commit_leaves_the_reader_caught_up() {
        let transcript = Transcript::new(Seq::new(3), Tail::default());
        let mut changes = transcript.changes();
        transcript.speaking(None);
        assert!(!changes.has_changed().unwrap());
        let taken = event(5, None, EventBody::PromptTaken { prompt: Seq::FIRST });
        // Another chat's commit added the last.
        transcript.committed([&taken], &now(6, Some(RUN), false));
        assert!(changes.has_changed().unwrap());
        assert_eq!(transcript.last_seq(), Seq::new(6));
        changes.mark_unchanged();
        transcript.committed([&taken], &now(6, Some(RUN), false));
        assert!(!changes.has_changed().unwrap());
    }
}
