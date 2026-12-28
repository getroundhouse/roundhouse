use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::model::SessionId;
use rrpc::Error;
use tracing::warn;

use super::lane::Takes;
use super::{HubSession, PreparedChat, ServedSession};

/// The worker's chats, which it keeps across dials.
#[derive(Default)]
pub struct OpenSessions {
    sessions: Mutex<Sessions>,
}

#[derive(Default)]
struct Sessions {
    /// What a session opened from now on takes too.
    takes: Takes,
    link: u64,
    chats: HashMap<SessionId, Chat>,
}

impl Sessions {
    fn prepare(&mut self, id: SessionId, chat: Arc<dyn PreparedChat>) -> rrpc::Result<()> {
        if self.takes >= Takes::Stops {
            return Err(Error::Unavailable);
        }
        self.chats.entry(id).or_default().prepared = Some(chat);
        Ok(())
    }

    fn takes_only(&mut self, takes: Takes) {
        self.takes = self.takes.max(takes);
        for chat in self.chats.values() {
            if let Some((session, _)) = &chat.live {
                session.takes_only(takes);
            }
        }
    }
}

#[derive(Default)]
struct Chat {
    prepared: Option<Arc<dyn PreparedChat>>,
    live: Option<(Arc<ServedSession>, HubSession)>,
}

impl Chat {
    fn route(&self) -> Option<HubSession> {
        let (_, route) = self.live.as_ref()?;
        Some(route.prepared_with(self.prepared.clone()))
    }
}

/// One dial. Even a delayed first request from an old dial must leave the new one in charge.
pub struct ConnectedSessions {
    worker: Arc<OpenSessions>,
    link: u64,
}

impl ConnectedSessions {
    /// Replaces what the chat was prepared with. It starts nothing and publishes nothing.
    pub fn prepare(&self, id: SessionId, chat: Arc<dyn PreparedChat>) -> rrpc::Result<()> {
        let mut sessions = self.worker.sessions.lock();
        if self.link != sessions.link {
            return Err(Error::Disconnected);
        }
        sessions.prepare(id, chat)
    }

    /// Each new processing watch needs a fresh report of outstanding commands, even on the same wire. Watching opens a
    /// chat that isn't prepared too, since the hub has to know what one runs before it can plan its next prompt.
    pub fn chat(&self, id: &SessionId, observing: bool) -> rrpc::Result<HubSession> {
        let mut sessions = self.worker.sessions.lock();
        if self.link != sessions.link {
            return Err(Error::Disconnected);
        }
        let takes = sessions.takes;
        if !observing && !sessions.chats.contains_key(id) {
            return Err(Error::Unavailable);
        }
        let chat = sessions.chats.entry(id.clone()).or_default();
        match &mut chat.live {
            Some((session, route)) if observing => *route = session.serving(None),
            Some(_) => {}
            None => {
                let session = Arc::new(ServedSession::open(id.clone()));
                // The hub still has to hear that the chat runs nothing, and to have its Stop answered.
                session.takes_only(takes);
                let route = session.serving(None);
                chat.live = Some((session, route));
            }
        }
        chat.route().ok_or(Error::Internal)
    }
}

impl OpenSessions {
    /// As [`ConnectedSessions::prepare`] does, whatever's connected.
    #[cfg(any(test, feature = "testing"))]
    pub fn prepare(&self, id: SessionId, chat: Arc<dyn PreparedChat>) -> rrpc::Result<()> {
        self.sessions.lock().prepare(id, chat)
    }

    /// Fence handlers that have already looked up a chat before accepting any calls on the next dial.
    pub fn connect(self: &Arc<Self>) -> ConnectedSessions {
        let mut sessions = self.sessions.lock();
        sessions.link += 1;
        for chat in sessions.chats.values_mut() {
            if let Some((session, route)) = &mut chat.live {
                *route = session.serving(None);
            }
        }
        ConnectedSessions { worker: self.clone(), link: sessions.link }
    }

    /// Takes no more prompts, for good. What's running goes on, and the hub can still read and stop it.
    pub fn refuse_work(&self) {
        self.sessions.lock().takes_only(Takes::Questions);
    }

    /// Takes only Stops for every session from now on, as [`ServedSession::close`] does for one.
    pub fn close(&self) {
        self.sessions.lock().takes_only(Takes::Stops);
    }

    /// Once every session is closed, resolves when no agent of theirs is left, or none that anything can wait for.
    ///
    /// # Errors
    ///
    /// Nothing saw some agent exit, so it may still be running.
    pub async fn exited(&self) -> Result<(), String> {
        let mut left = Ok(());
        for session in self.all() {
            if let Err(error) = session.exited().await {
                warn!(name: "session.agent_left", session = %session.id(), %error, "An agent wasn't seen to exit");
                left = Err(format!("an agent wasn't seen to exit: {error}"));
            }
        }
        left
    }

    /// Once every session is closed, resolves when the hub has recorded all that each did. One that can't publish the
    /// rest has said so in the log, and isn't waited for.
    pub async fn recorded(&self) {
        for session in self.all() {
            let _unpublished = session.recorded().await;
        }
    }

    /// Resolves when the hub has recorded all that each has published so far.
    #[cfg(any(test, feature = "testing"))]
    pub async fn flushed(&self) -> rrpc::Result<()> {
        for session in self.all() {
            session.flushed().await?;
        }
        Ok(())
    }

    /// Each ends by itself, so waiting for them in turn holds none of them up.
    fn all(&self) -> Vec<Arc<ServedSession>> {
        let sessions = self.sessions.lock();
        sessions.chats.values().filter_map(|chat| chat.live.as_ref().map(|(session, _)| session.clone())).collect()
    }
}
