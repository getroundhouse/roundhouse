//! Tells the hub on a thread apart from the voice's, so the voice never waits on the hub.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use protocol::client::conversation::{SessionConversationEnd, SessionReplyHeard, SessionSpeaking};
use protocol::event::SessionEvent;
use protocol::model::{Session, SessionId};
use protocol::tail::Tail;

use super::reading::Reading;
use super::telling::{Do, FromVoice, ToHub, ToVoice};
use crate::Hub;
use crate::client::{ClientError, LiveItem, LiveLog, Place, Result};

pub trait Voice: Send + 'static {
    type Said: Send + 'static;

    fn act(&mut self, what: ToVoice);

    fn said(&self) -> flume::Receiver<Self::Said>;

    /// `None` for what reading out doesn't take, such as a failure, which the voice shows itself. After one, it says it
    /// stopped, if it did.
    fn read(&mut self, said: Self::Said) -> Option<FromVoice>;

    /// What comes while it can't, as while its files are fetched, isn't read out.
    fn ready(&self) -> bool {
        true
    }
}

enum Command {
    Stop,
    Talk,
    LetGo { sent: bool },
    Leave(Ending),
}

/// Ending the mode, in its place in the chat's line of prompts, with who hears how it went. Wherever it's dropped, the
/// place leaves, so no prompt waits for an end that won't be told.
struct Ending {
    place: Place,
    answer: flume::Sender<Result<()>>,
}

/// How long leaving waits for the voice to say it stopped, so how far it got lands before the mode ends.
const LEAVING_WAITS: Duration = Duration::from_secs(2);

/// What the voice is reading.
const NOTHING: u8 = 0;
const A_LINE: u8 = 1;
const A_REPLY: u8 = 2;

/// Dropping it stops the voice. The hub settles what it hadn't said the end of, as the mode moves or ends.
pub struct ReadingOut {
    commands: flume::Sender<Command>,
    reading: Arc<AtomicU8>,
    /// Held while it's there, so what tells the hub what it heard stops waiting for a connection once it's gone.
    _here: flume::Sender<()>,
}

impl ReadingOut {
    pub fn start(hub: &Hub, session: &Session, voice: impl Voice, tell: flume::Sender<()>) -> Self {
        let log = hub.open_live_log(session);
        let (commands, take) = flume::unbounded();
        let reading = Arc::new(AtomicU8::new(NOTHING));
        let (to_hub, outbox) = flume::unbounded();
        let (here, gone) = flume::bounded(1);
        let (id, telling, rounds) = (session.id.clone(), hub.clone(), hub.rounds());
        // A thread that can't start leaves the hub to settle what it'd have said.
        let _ = thread::Builder::new()
            .name("telling-the-hub-what-was-heard".into())
            .spawn(move || tell_the_hub(&id, &telling, &outbox, &Waiting { rounds, gone }));
        let follower = Follower {
            log,
            voice,
            commands: take,
            to_hub,
            reading: None,
            before: Vec::new(),
            tail: Tail::default(),
            is_reading: reading.clone(),
            tell,
        };
        // One that can't start reads nothing, as with no voice.
        let _ = thread::Builder::new().name("reading-out".into()).spawn(move || follower.run());
        Self { commands, reading, _here: here }
    }

    pub fn stop(&self) {
        let _ = self.commands.send(Command::Stop);
    }

    pub fn talk(&self) {
        let _ = self.commands.send(Command::Talk);
    }

    pub fn let_go(&self, sent: bool) {
        let _ = self.commands.send(Command::LetGo { sent });
    }

    /// Stops the voice, tells the hub how each reply ended, then ends the mode in its `place` in the chat's line, in
    /// that order, on threads that finish by themselves. `answer` hears how ending it went.
    pub(crate) fn leave(self, place: Place, answer: flume::Sender<Result<()>>) {
        // Reading out that's gone drops the answer, which says the mode didn't end.
        let _ = self.commands.send(Command::Leave(Ending { place, answer }));
    }

    pub fn reading(&self) -> bool {
        self.reading.load(Ordering::Acquire) != NOTHING
    }

    pub fn reading_a_reply(&self) -> bool {
        self.reading.load(Ordering::Acquire) == A_REPLY
    }
}

struct Follower<V> {
    log: LiveLog,
    voice: V,
    commands: flume::Receiver<Command>,
    to_hub: flume::Sender<Tell>,
    /// `None` until the chat's tail has come, so what was recorded before is known.
    reading: Option<Reading>,
    before: Vec<SessionEvent>,
    tail: Tail,
    is_reading: Arc<AtomicU8>,
    tell: flume::Sender<()>,
}

enum Tell {
    Hub(ToHub),
    End(Ending),
}

enum Woken<S> {
    Changed,
    Said(S),
    Command(Command),
    Gone,
    Late,
}

impl<V: Voice> Follower<V> {
    fn run(mut self) {
        let said = self.voice.said();
        let mut leaving: Option<Instant> = None;
        let mut ending = None;
        loop {
            let selector = flume::Selector::new()
                .recv(self.log.changed(), |changed| changed.map_or(Woken::Gone, |()| Woken::Changed))
                .recv(&said, |said| said.map_or(Woken::Gone, Woken::Said));
            let woken = match leaving {
                // The commands are done with once leaving, and their sender may have gone.
                Some(until) => selector.wait_deadline(until).unwrap_or(Woken::Late),
                None => selector.recv(&self.commands, |command| command.map_or(Woken::Gone, Woken::Command)).wait(),
            };
            let done = match woken {
                Woken::Changed => self.log.take().into_iter().flat_map(|item| self.came(item)).collect(),
                Woken::Said(said) => match (self.voice.read(said), self.reading.as_mut()) {
                    (Some(from), Some(reading)) => reading.voice(from),
                    _ => Vec::new(),
                },
                Woken::Command(command) => {
                    let Some(reading) = self.reading.as_mut() else {
                        // Before the tail has come, nothing is being read, and leaving only ends the mode.
                        if let Command::Leave(leave) = command {
                            ending = Some(leave);
                            break;
                        }
                        continue;
                    };
                    match command {
                        Command::Stop => reading.stop(),
                        Command::Talk => reading.talk(),
                        Command::LetGo { sent } => {
                            reading.let_go(sent);
                            Vec::new()
                        }
                        Command::Leave(leave) => {
                            ending = Some(leave);
                            leaving = Some(Instant::now() + LEAVING_WAITS);
                            reading.stop()
                        }
                    }
                }
                Woken::Gone | Woken::Late => break,
            };
            self.carry_out(done);
            if leaving.is_some() && !self.reading.as_ref().is_some_and(Reading::reading) {
                break;
            }
        }
        self.voice.act(ToVoice::Stop);
        if let Some(ending) = ending {
            let _ = self.to_hub.send(Tell::End(ending));
        }
        self.set_reading(NOTHING);
    }

    fn came(&mut self, item: LiveItem) -> Vec<Do> {
        match item {
            LiveItem::Before(event) => {
                self.before.push(*event);
                return Vec::new();
            }
            LiveItem::Tail(tail) => self.tail = *tail,
            LiveItem::Delta(delta) => self.tail.apply(&delta),
            LiveItem::Event(event) => {
                self.tail.on_event(event.seq, event.run, &event.body);
                if let Some(reading) = self.reading.as_mut() {
                    let mut done = reading.recorded(&event);
                    done.extend(reading.streaming(&self.tail));
                    return done;
                }
            }
        }
        if let Some(reading) = self.reading.as_mut() {
            return reading.streaming(&self.tail);
        }
        let mut reading = Reading::from(&self.tail);
        for event in self.before.drain(..) {
            reading.before(&event);
        }
        self.reading = Some(reading);
        Vec::new()
    }

    /// Does what reading out said, in order. What's for a voice that can't read yet is told back to the reading as
    /// unread, which may say more to do.
    fn carry_out(&mut self, mut done: Vec<Do>) {
        while !done.is_empty() {
            let mut unread = Vec::new();
            for what in done {
                match what {
                    Do::Voice(ToVoice::Say { text, .. } | ToVoice::End(text)) if !self.voice.ready() => {
                        if !unread.contains(&text) {
                            unread.push(text);
                        }
                    }
                    Do::Voice(what) => self.voice.act(what),
                    Do::Hub(what) => {
                        let _ = self.to_hub.send(Tell::Hub(what));
                    }
                }
            }
            done = match self.reading.as_mut() {
                Some(reading) => unread.into_iter().flat_map(|text| reading.voice(FromVoice::Unread(text))).collect(),
                None => Vec::new(),
            };
        }
        let now = match self.reading.as_ref() {
            Some(reading) if reading.reading_a_reply() => A_REPLY,
            Some(reading) if reading.reading() => A_LINE,
            Some(_) | None => NOTHING,
        };
        self.set_reading(now);
    }

    fn set_reading(&self, now: u8) {
        if self.is_reading.swap(now, Ordering::AcqRel) != now {
            let _ = self.tell.try_send(());
        }
    }
}

struct Waiting {
    rounds: flume::Receiver<()>,
    gone: flume::Receiver<()>,
}

impl Waiting {
    /// Waits for the next connection that has caught up. `false` once the reading out has gone instead.
    fn next_round(&self) -> bool {
        flume::Selector::new().recv(&self.rounds, |round| round.is_ok()).recv(&self.gone, |_| false).wait()
    }

    /// Tells again with `tell` on each connection that catches up, while the last answer says its connection was lost.
    fn again_while_lost<T>(&self, mut told: Result<T>, tell: impl Fn() -> Result<T>) -> Result<T> {
        while told.as_ref().is_err_and(ClientError::is_disconnected) && self.next_round() {
            told = tell();
        }
        told
    }
}

/// Tells the hub what comes through `outbox`, in turn, so how a reply ended lands after how far it got, and before the
/// mode ends. What a lost connection didn't take is told again once the next has caught up, except how far a reply got,
/// which the next says anyway. What the hub refuses isn't told again, since it settles what the device doesn't say.
fn tell_the_hub(id: &SessionId, hub: &Hub, outbox: &flume::Receiver<Tell>, waiting: &Waiting) {
    while let Ok(what) = outbox.recv() {
        match what {
            Tell::Hub(ToHub::Speaking(through)) => {
                let _ = hub.call(SessionSpeaking { id: id.clone(), through });
            }
            Tell::Hub(ToHub::Heard { message, ending }) => {
                let heard = || hub.call(SessionReplyHeard { id: id.clone(), message: message.clone(), ending });
                let _ = waiting.again_while_lost(heard(), heard);
            }
            Tell::End(Ending { place, answer }) => {
                let end = || hub.call(SessionConversationEnd { id: id.clone() }).map(drop);
                place.wait_turn();
                let told = end();
                // A prompt written after waits for the hub's first answer, and not for a next connection, which may
                // never come.
                drop(place);
                // Whoever asked may no longer listen.
                let _ = answer.send(waiting.again_while_lost(told, end));
            }
        }
    }
}
