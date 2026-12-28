use parking_lot::Mutex;
use protocol::event::SessionEvent;
use protocol::model::{RunId, Seq, SpokenThrough, SubagentId};
use protocol::tail::{StreamDelta, Tail, TailMessage};
use protocol::worker::sessions::{LiveChange, LiveOutput, LiveUpdate};
use tokio::sync::{broadcast, watch};

const LIVE_CAPACITY: usize = 4096;

/// What a chat's readers follow: how far its log goes, and what its agent is writing past that. It decides nothing.
/// The chat's owner writes it, once what it says is committed.
pub(crate) struct Transcript {
    state: Mutex<State>,
    /// Readers that sample current writing need only a wake, even after a burst of deltas.
    changes: watch::Sender<()>,
}

struct State {
    last_seq: Seq,
    /// Only its current run's output counts, so a replaced agent's can't appear beside its replacement's.
    run: Option<RunId>,
    tail: Tail,
    /// Cover lines are said only while someone listens.
    conversing: bool,
    version: u64,
    /// Keep the large buffer only while someone is subscribed.
    live: Option<broadcast::Sender<Live>>,
}

/// `version` puts every change in one order, so a subscriber can tell what a snapshot already includes.
#[derive(Clone, Debug)]
pub(crate) struct Live {
    pub version: u64,
    pub item: LiveItem,
}

#[derive(Clone, Debug)]
pub(crate) enum LiveItem {
    /// The log goes through `seq`. That can be more than one event further than before.
    Appended {
        seq: Seq,
    },
    Delta(StreamDelta),
    /// The tail changed by more than a delta says, so each subscriber is sent it whole.
    Rewritten,
}

/// The chat as its last commit left it.
pub(crate) struct Now {
    pub through: Seq,
    pub run: Option<RunId>,
    pub conversing: bool,
}

pub(crate) struct Snapshot {
    pub last_seq: Seq,
    pub tail: Tail,
    pub version: u64,
}

impl Transcript {
    /// `tail` is what the log says of the run under way, as [`Tail::on_event`] reads it.
    pub(crate) fn new(last_seq: Seq, tail: Tail) -> Self {
        let state = State { last_seq, run: None, tail, conversing: false, version: 0, live: None };
        Self { state: Mutex::new(state), changes: watch::channel(()).0 }
    }

    /// `events` in the log's order. The log can go further, since another chat's commit can write to this one's,
    /// though nothing that ends what the agent is writing. Showing the same commit twice changes nothing.
    pub(crate) fn committed<'a>(&self, events: impl IntoIterator<Item = &'a SessionEvent>, now: &Now) {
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
            if uncovered {
                // Subscribers read the log through the snapshot's place too.
                return Some(LiveItem::Rewritten);
            }
            (state.last_seq > before).then_some(LiveItem::Appended { seq: state.last_seq })
        });
    }

    /// Takes the place of what was being written. Which subagents carry on in the background is the log's to say.
    pub(crate) fn replace(&self, output: LiveOutput) {
        self.change(|state| {
            if output.run != state.run {
                return None;
            }
            let LiveOutput { run, messages, retrying, covering } = output;
            let covering = covering.filter(|_| state.conversing).map(Box::new);
            let messages: Vec<_> = messages.into_iter().map(|message| TailMessage { run, ..message }).collect();
            let same =
                state.tail.messages == messages && state.tail.retrying == retrying && state.tail.covering == covering;
            state.tail = Tail { messages, retrying, covering, ..std::mem::take(&mut state.tail) };
            (!same).then_some(LiveItem::Rewritten)
        });
    }

    pub(crate) fn live(&self, LiveUpdate { run, change }: LiveUpdate) {
        self.change(|state| {
            if state.run != Some(run) {
                return None;
            }
            match change {
                LiveChange::Wrote(delta) => {
                    let delta = StreamDelta { run: Some(run), ..delta };
                    state.tail.apply(&delta);
                    return Some(LiveItem::Delta(delta));
                }
                LiveChange::Retrying(retrying) => state.tail.retrying(run, retrying),
                LiveChange::Covering(line) if state.conversing => state.tail.covering(run, line),
                LiveChange::Covering(_) => return None,
                LiveChange::Covered(wait) => {
                    let before = state.tail.covering.is_some();
                    state.tail.covered(run, wait);
                    if !before || state.tail.covering.is_some() {
                        return None;
                    }
                }
            }
            Some(LiveItem::Rewritten)
        });
    }

    /// Called after every change, whether or not this one moved.
    pub(crate) fn speaking(&self, through: Option<SpokenThrough>) {
        self.change(|state| {
            let moved = state.tail.speaking != through;
            state.tail.speaking = through;
            moved.then_some(LiveItem::Rewritten)
        });
    }

    pub(crate) fn last_seq(&self) -> Seq {
        self.state.lock().last_seq
    }

    /// A new turn can clear Retry without adding an event.
    pub(crate) fn turn_started(&self) {
        self.changes.send_replace(());
    }

    pub(crate) fn changes(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Live> {
        self.state.lock().live.get_or_insert_with(|| broadcast::channel(LIVE_CAPACITY).0).subscribe()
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

    pub(crate) fn snapshot(&self) -> Snapshot {
        let state = self.state.lock();
        Snapshot { last_seq: state.last_seq, tail: state.tail.clone(), version: state.version }
    }

    /// Sends under the lock, so the order items are sent in matches `version`.
    fn change(&self, change: impl FnOnce(&mut State) -> Option<LiveItem>) {
        let mut state = self.state.lock();
        let Some(item) = change(&mut state) else { return };
        state.version += 1;
        let version = state.version;
        self.changes.send_replace(());
        if state.live.as_ref().is_some_and(|live| live.send(Live { version, item }).is_err()) {
            // The last subscriber has gone.
            state.live = None;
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

    fn event(seq: u64, run: Option<RunId>, body: EventBody) -> SessionEvent {
        SessionEvent { run, ..fixtures::event(Seq::new(seq), body) }
    }

    fn now(through: u64, run: Option<RunId>, conversing: bool) -> Now {
        Now { through: Seq::new(through), run, conversing }
    }

    fn written(transcript: &Transcript) -> Vec<String> {
        let (_, tail) = transcript.writing(None, true);
        tail.messages.iter().map(|message| message.message_id.to_string()).collect()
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

    #[tokio::test]
    async fn a_subscriber_hears_each_change_once_in_order() {
        let transcript = Transcript::new(Seq::new(3), Tail::default());
        let mut live = transcript.subscribe();
        transcript.speaking(None);
        let taken = event(5, None, EventBody::PromptTaken { prompt: Seq::FIRST });
        for _ in 0..2 {
            // Another chat's commit added the last.
            transcript.committed([&taken], &now(6, Some(RUN), false));
        }
        transcript.live(wrote(RUN, "m"));
        let (first, second) = (live.recv().await.unwrap(), live.recv().await.unwrap());
        assert!(matches!((first.version, first.item), (1, LiveItem::Appended { seq }) if seq == Seq::new(6)));
        assert!(matches!((second.version, second.item), (2, LiveItem::Delta(_))));
        assert!(live.try_recv().is_err(), "nothing else changed");
        assert_eq!(transcript.snapshot().version, 2);
    }
}
