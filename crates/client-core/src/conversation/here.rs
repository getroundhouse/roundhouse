use protocol::model::{DeviceId, Session, SessionId};
use protocol::tail::Tail;

use super::bar::{Bar, HereNow, Shows};
use super::reading_out::{ReadingOut, Voice};
use crate::Hub;
use crate::client::Reply;
use protocol::client::conversation::SessionConversationEnd;

pub struct Conversation {
    /// `None` until there's been a connection.
    this: Option<DeviceId>,
    session: SessionId,
    reading: Option<ReadingOut>,
    /// This device turned the mode off, and the chat's record doesn't say so yet, so it doesn't read again meanwhile.
    left: bool,
    bar: Bar,
}

impl Conversation {
    pub fn new(session: SessionId) -> Self {
        Self { this: None, session, reading: None, left: false, bar: Bar::default() }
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
        if here && !session.is_open() && !self.left {
            // The chat is closed here, so nothing shows the hub refusing.
            drop(self.end(hub));
            return;
        }
        let reads = here && !self.left;
        if reads != self.reading.is_some() {
            self.reading = reads.then(|| ReadingOut::start(hub, session, voice(), tell.clone()));
        }
    }

    /// How far the voice got reaches the hub first, so it needn't settle it. On a refusal, a client says why and calls
    /// [`Self::refused`].
    pub fn end(&mut self, hub: &Hub) -> Reply<()> {
        self.left = true;
        if let Some(reading) = self.reading.take() {
            return reading.leave();
        }
        let id = self.session.clone();
        hub.start(move |connection| connection.call(SessionConversationEnd { id }).map(drop))
    }

    pub fn refused(&mut self) {
        self.left = false;
    }

    pub fn is_here(&self) -> bool {
        self.reading.is_some()
    }

    pub fn talk(&self) {
        if let Some(reading) = &self.reading {
            reading.talk();
        }
    }

    /// The person stopped talking, having `sent` what they said, or dropped it.
    pub fn let_go(&self, sent: bool) {
        if let Some(reading) = &self.reading {
            reading.let_go(sent);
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
