use protocol::client::conversation::SessionConversationEnd;
use protocol::model::{DeviceId, Session, SessionId};
use protocol::tail::Tail;

use super::bar::{Bar, HereNow, Shows};
use super::reading_out::{ReadingOut, Voice};
use crate::Hub;
use crate::client::{Reply, Result};

pub struct Conversation {
    /// `None` until there's been a connection.
    this: Option<DeviceId>,
    session: SessionId,
    reading: Option<ReadingOut>,
    /// This device turned the mode off, and the chat's record doesn't say so yet, so it doesn't read again meanwhile.
    left: bool,
    /// From [`Self::talk`] to [`Self::let_go`], while the person talks and what they said settles.
    talking: bool,
    /// Who asked to end the mode while the person was talking, which waits for what they said, so it's taken as said
    /// out loud.
    ending: Vec<flume::Sender<Result<()>>>,
    bar: Bar,
}

impl Conversation {
    pub fn new(session: SessionId) -> Self {
        Self {
            this: None,
            session,
            reading: None,
            left: false,
            talking: false,
            ending: Vec::new(),
            bar: Bar::default(),
        }
    }

    /// Says on `tell` when what it reads changes. Once the chat is closed here, turns the mode off, as closing its tab
    /// stops the conversation.
    pub fn follow<V: Voice>(
        &mut self,
        hub: &Hub,
        session: &Session,
        voice: impl FnOnce() -> V,
        tell: &flume::Sender<()>,
    ) {
        debug_assert_eq!(session.id, self.session);
        self.this = hub.device();
        self.bar.saw(session, self.this.as_ref());
        let here = session.interaction.device().is_some_and(|device| Some(&device.id) == self.this.as_ref());
        self.left &= here;
        if here && !session.is_open() && !self.left && self.ending.is_empty() {
            // The chat is closed here, so nothing shows the hub refusing.
            drop(self.end(hub));
            return;
        }
        let reads = here && !self.left;
        if reads != self.reading.is_some() {
            self.reading = reads.then(|| ReadingOut::start(hub, session, voice(), tell.clone()));
        }
    }

    /// How far the voice got reaches the hub first, so it needn't settle it. It takes a place in the chat's line of
    /// prompts, so every prompt written before reaches the hub first, and what was said is taken as said, and one
    /// written after waits until the hub has answered. While the person is talking, it waits for [`Self::let_go`]. On a
    /// refusal, a client says why and calls [`Self::refused`].
    pub fn end(&mut self, hub: &Hub) -> Reply<()> {
        let (answer, reply) = Reply::channel();
        if self.talking {
            self.ending.push(answer);
        } else {
            self.end_now(hub, answer);
        }
        reply
    }

    fn end_now(&mut self, hub: &Hub, answer: flume::Sender<Result<()>>) {
        self.left = true;
        let place = hub.line_up(&self.session);
        if let Some(reading) = self.reading.take() {
            return reading.leave(place, answer);
        }
        let id = self.session.clone();
        // One that can't start drops the answer, which says the connection was lost, and the place, so no prompt waits
        // for it.
        drop(hub.start(move |connection| {
            place.wait_turn();
            let _ = answer.send(connection.call(SessionConversationEnd { id }).map(drop));
            Ok(())
        }));
    }

    pub fn refused(&mut self) {
        self.left = false;
    }

    pub fn is_here(&self) -> bool {
        self.reading.is_some()
    }

    /// Each is followed by [`Self::let_go`].
    pub fn talk(&mut self) {
        self.talking = true;
        if let Some(reading) = &self.reading {
            reading.talk();
        }
    }

    /// The person stopped talking, having `sent` what they said, or dropped it. What they sent has been written in the
    /// chat by now, so the mode ends after it if that was asked for meanwhile.
    pub fn let_go(&mut self, hub: &Hub, sent: bool) {
        self.talking = false;
        if let Some(reading) = &self.reading {
            reading.let_go(sent);
        }
        for answer in std::mem::take(&mut self.ending) {
            self.end_now(hub, answer);
        }
    }

    pub fn stop_voice(&self) {
        if let Some(reading) = &self.reading {
            reading.stop();
        }
    }

    pub fn reading(&self) -> bool {
        self.reading.as_ref().is_some_and(ReadingOut::reading)
    }

    pub fn shows(&self, session: &Session, tail: &Tail, here: &HereNow) -> Shows {
        debug_assert_eq!(session.id, self.session);
        self.bar.shows(session, tail, self.this.as_ref(), here)
    }

    /// Whether it's reading a reply out, and not only a line said for the agent, which the bar shows as the agent at
    /// work.
    pub fn reading_a_reply(&self) -> bool {
        self.reading.as_ref().is_some_and(ReadingOut::reading_a_reply)
    }
}
