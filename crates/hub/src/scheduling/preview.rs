//! What the agent is writing now, shown before the log has it. Nothing waits for it or decides from it, and losing it
//! loses only the preview.

use std::collections::VecDeque;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::event::EventBody;
use protocol::model::{RunId, SessionId};
use protocol::tail::{DeltaChange, Tail};
use protocol::worker::sessions::{LiveChange, LiveOutput, LiveUpdate, SessionsClient, WorkerEvent};
use rrpc::{Error, Event, Update};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::session::Transcript;

/// Past this many, the oldest is forgotten, and writing from before it isn't shown.
const ENDS: usize = 256;

/// One connection's. Dropping it ends it.
pub(super) struct Preview {
    shown: Arc<Shown>,
    following: JoinHandle<()>,
}

struct Shown {
    transcript: Arc<Transcript>,
    ends: Mutex<Ends>,
    /// How far the log has the worker's events. `None` until the worker has opened the chat, and has no output for it.
    committed: watch::Sender<Option<u64>>,
}

/// The worker numbers what it writes by the last event before it, and sends the two apart. So writing waits for the log
/// to get that far, and what the log has finished since is left out.
#[derive(Default)]
struct Ends {
    kept: VecDeque<(u64, End)>,
    forgotten: u64,
}

enum End {
    Said(RunId, Box<EventBody>),
    Turn(RunId),
    Run(RunId),
}

impl Preview {
    pub(super) fn start(session: SessionId, client: SessionsClient, transcript: Arc<Transcript>) -> Self {
        let shown = Arc::new(Shown { transcript, ends: Mutex::default(), committed: watch::channel(None).0 });
        let following = tokio::spawn(shown.clone().follow(session, client));
        Self { shown, following }
    }

    /// Before the log has the event, so nothing it finishes can be shown after it.
    pub(super) fn recording(&self, event: &Event<WorkerEvent, u64>) {
        if let Some(end) = End::of(&event.value) {
            self.shown.ends.lock().add(event.position, end);
        }
    }

    /// Once the transcript has it.
    pub(super) fn committed(&self, through: u64) {
        self.shown.committed.send_if_modified(|committed| {
            let further = Some(through) > *committed;
            *committed = Some(through).max(*committed);
            further
        });
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.following.abort();
    }
}

impl Shown {
    async fn follow(self: Arc<Self>, session: SessionId, client: SessionsClient) {
        // The worker opens a chat for its events alone, and refuses to watch the output of one it hasn't opened.
        self.reached(0).await;
        // One that fell behind starts again from what's being written now.
        while self.watch(&session, &client).await == Err(Error::Lagged) {}
    }

    async fn watch(&self, session: &SessionId, client: &SessionsClient) -> rrpc::Result<()> {
        let (writing, mut updates) = client.output(session.clone()).watch().await?.into_parts();
        self.replace(writing, updates.through()).await;
        loop {
            let update = updates.next().await?;
            match update {
                Update::Replace(writing) => self.replace(writing, updates.through()).await,
                Update::Value(update) => self.update(update, updates.through()).await,
                Update::Progress => {}
            }
        }
    }

    async fn replace(&self, writing: LiveOutput, after: u64) {
        self.reached(after).await;
        let mut ends = self.ends.lock();
        if let Some(writing) = ends.unfinished(writing, after, &self.transcript) {
            self.transcript.replace(writing);
        }
    }

    async fn update(&self, update: LiveUpdate, after: u64) {
        self.reached(after).await;
        let mut ends = self.ends.lock();
        if ends.leave(&update, after, &self.transcript) {
            self.transcript.live(update);
        }
    }

    async fn reached(&self, after: u64) {
        // The sender is `self`'s.
        let _ = self.committed.subscribe().wait_for(|committed| *committed >= Some(after)).await;
    }
}

impl Ends {
    fn add(&mut self, position: u64, end: End) {
        self.kept.push_back((position, end));
        if self.kept.len() > ENDS
            && let Some((position, _)) = self.kept.pop_front()
        {
            self.forgotten = position;
        }
    }

    /// Nothing the worker sends later is from before `after`. Whether none of the rest finished it is for the caller.
    fn known_since(&mut self, after: u64) -> bool {
        while self.kept.pop_front_if(|(position, _)| *position <= after).is_some() {}
        after >= self.forgotten
    }

    fn unfinished(&mut self, writing: LiveOutput, after: u64, transcript: &Transcript) -> Option<LiveOutput> {
        if !self.known_since(after) {
            return None;
        }
        if self.kept.is_empty() {
            return Some(writing);
        }
        let LiveOutput { run, messages, retrying, covering } = writing;
        let mut tail = Tail { messages, retrying, covering: covering.map(Box::new), ..in_background(transcript) };
        self.finish(&mut tail);
        let Tail { messages, retrying, covering, .. } = tail;
        Some(LiveOutput { run, messages, retrying, covering: covering.map(|covering| *covering) })
    }

    /// Whether the log leaves `update` to be shown.
    fn leave(&mut self, update: &LiveUpdate, after: u64, transcript: &Transcript) -> bool {
        if !self.known_since(after) {
            return false;
        }
        if self.kept.is_empty() {
            return true;
        }
        let mut tail = in_background(transcript);
        match &update.change {
            // Each only clears.
            LiveChange::Covered(_) => return true,
            LiveChange::Wrote(delta) if matches!(delta.change, DeltaChange::MessageStop) => return true,
            LiveChange::Wrote(delta) => tail.apply(delta),
            LiveChange::Retrying(retrying) => tail.retrying(update.run, *retrying),
            LiveChange::Covering(line) => tail.covering(update.run, line.clone()),
        }
        self.finish(&mut tail);
        !tail.messages.is_empty() || tail.retrying.is_some() || tail.covering.is_some()
    }

    fn finish(&self, tail: &mut Tail) {
        for (_, end) in &self.kept {
            match end {
                End::Said(run, body) => tail.on_agent_event(*run, body),
                End::Turn(run) => tail.turn_ended(Some(*run)),
                End::Run(run) => tail.agent_exited(Some(*run)),
            }
        }
    }
}

/// The subagents that go on writing once the turn has ended.
fn in_background(transcript: &Transcript) -> Tail {
    let (_, writing) = transcript.writing(None, false);
    Tail { in_background: writing.in_background, ..Tail::default() }
}

impl End {
    #[expect(clippy::wildcard_enum_match_arm, reason = "only what ends some writing counts, as `Tail` reads it")]
    fn of(event: &WorkerEvent) -> Option<Self> {
        match event {
            WorkerEvent::TurnEnded { run, .. } => Some(Self::Turn(*run)),
            WorkerEvent::RunExited { run, .. } => Some(Self::Run(*run)),
            WorkerEvent::Said { run, said } => match &said.body {
                // Without what it says, which can be long.
                EventBody::Assistant { message_id, subagent, .. } => {
                    let (message_id, subagent) = (message_id.clone(), subagent.clone());
                    let (model, blocks, first_index) = (None, Vec::new(), None);
                    let body = EventBody::Assistant { message_id, subagent, model, blocks, first_index };
                    Some(Self::Said(*run, Box::new(body)))
                }
                body @ (EventBody::SubagentStarted { .. }
                | EventBody::SubagentEnded { .. }
                | EventBody::RequestFailed { subagent: None, .. }) => Some(Self::Said(*run, Box::new(body.clone()))),
                _ => None,
            },
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::poll_fn;
    use std::pin::pin;
    use std::task::Poll;
    use std::time::Duration;

    use hub_scheduling::testing::running;
    use protocol::fixtures::events::text;
    use protocol::model::Seq;
    use protocol::tail::{StreamDelta, TailMessage};
    use protocol::worker::sessions::Said;
    use rrpc::SourceId;
    use test_worker::ScriptedSessions;
    use waiting::task::for_signal;

    use super::*;
    use crate::session::Now;

    const RUN: RunId = RunId::new(1);

    fn transcript() -> Arc<Transcript> {
        let transcript = Transcript::new(Seq::FIRST, Tail::default());
        transcript.committed([], &Now { through: Seq::FIRST, run: Some(RUN), conversing: false });
        Arc::new(transcript)
    }

    fn preview() -> Preview {
        let transcript = transcript();
        let shown = Arc::new(Shown { transcript, ends: Mutex::default(), committed: watch::channel(None).0 });
        Preview { shown, following: tokio::spawn(std::future::pending()) }
    }

    fn wrote(message: &str) -> LiveUpdate {
        let change = DeltaChange::Text { index: 0, text: "Found".into() };
        let delta = StreamDelta { run: None, message_id: message.into(), subagent: None, change };
        LiveUpdate { run: RUN, change: LiveChange::Wrote(delta) }
    }

    fn writing<const N: usize>(messages: [&str; N]) -> LiveOutput {
        let messages =
            messages.map(|id| TailMessage { run: Some(RUN), message_id: id.into(), subagent: None, blocks: vec![] });
        LiveOutput { run: Some(RUN), messages: messages.into(), ..LiveOutput::default() }
    }

    fn said(position: u64, message: &str) -> Event<WorkerEvent, u64> {
        let said = Said { body: text(message, "Found it."), timing: None, raw: None, files: Vec::new() };
        let source = SourceId { source: [1; 16], generation: [1; 16] };
        let value = WorkerEvent::Said { run: RUN, said: Box::new(said) };
        Event { method: String::new(), source, position, value }
    }

    impl Preview {
        fn shows(&self) -> Vec<String> {
            let (_, tail) = self.shown.transcript.writing(None, true);
            tail.messages.iter().map(|message| message.message_id.to_string()).collect()
        }
    }

    #[tokio::test]
    async fn writing_shows_once_the_log_has_all_that_came_before_it_and_never_after_its_end() {
        let preview = preview();
        let mut early = pin!(preview.shown.update(wrote("a"), 2));
        assert!(poll_fn(|cx| Poll::Ready(early.as_mut().poll(cx).is_pending())).await);
        assert_eq!(preview.shows(), [""; 0]);
        preview.committed(2);
        early.await;
        assert_eq!(preview.shows(), ["a"]);

        // The two arrive apart, so the log can have a message before all of its writing gets here.
        preview.recording(&said(3, "b"));
        preview.committed(3);
        preview.shown.update(wrote("b"), 2).await;
        assert_eq!(preview.shows(), ["a"]);
        preview.shown.replace(writing(["b", "c"]), 2).await;
        assert_eq!(preview.shows(), ["c"]);
    }

    #[tokio::test]
    async fn writing_from_too_long_ago_to_know_its_end_isnt_shown() {
        let preview = preview();
        let last = ENDS as u64 + 1;
        for position in 1..=last {
            preview.recording(&said(position, "said"));
        }
        preview.committed(last);
        preview.shown.update(wrote("old"), 0).await;
        assert_eq!(preview.shows(), [""; 0]);
        preview.shown.update(wrote("new"), last).await;
        assert_eq!(preview.shows(), ["new"]);
    }
    /// The worker opens a chat for its events, and has no output for one it hasn't opened.
    #[expect(clippy::disallowed_methods, reason = "the paused clock moves only once nothing else has any work left")]
    #[tokio::test(start_paused = true)]
    async fn output_is_asked_for_only_once_the_worker_has_opened_the_chat() {
        let (worker, chat) = (ScriptedSessions::default(), SessionId::from("s"));
        worker.writes(&chat, writing(["m"]));
        let link = worker.connect();
        let preview = Preview::start(chat.clone(), link.client(), transcript());
        tokio::time::sleep(Duration::from_secs(1)).await;

        worker.publish(&chat, WorkerEvent::ExecutionChanged(Box::new(running())));
        let events = link.client().events(chat.clone()).process_with(|_| async { Ok(()) }).watch().await.unwrap();
        preview.committed(events.cursor().through);

        let mut changes = preview.shown.transcript.changes();
        for_signal("the writing to show", changes.wait_for(|()| !preview.shows().is_empty())).await.unwrap();
        assert_eq!(preview.shows(), ["m"]);
    }
}
