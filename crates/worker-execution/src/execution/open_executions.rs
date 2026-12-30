use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::model::ChatId;
use rrpc::Error;
use tracing::warn;

use super::lane::Takes;
use super::{HubExecution, PreparedChat, ServedExecution};

/// The worker's chats, which it keeps across dials.
#[derive(Default)]
pub struct OpenExecutions {
    executions: Mutex<Executions>,
}

#[derive(Default)]
struct Executions {
    /// What a chat opened from now on takes too.
    takes: Takes,
    link: u64,
    chats: HashMap<ChatId, Chat>,
}

impl Executions {
    fn prepare(&mut self, id: ChatId, chat: Arc<dyn PreparedChat>) -> rrpc::Result<()> {
        if self.takes >= Takes::Stops {
            return Err(Error::Unavailable);
        }
        self.chats.entry(id).or_default().prepared = Some(chat);
        Ok(())
    }

    fn takes_only(&mut self, takes: Takes) {
        self.takes = self.takes.max(takes);
        for chat in self.chats.values() {
            if let Some((chat, _)) = &chat.live {
                chat.takes_only(takes);
            }
        }
    }
}

#[derive(Default)]
struct Chat {
    prepared: Option<Arc<dyn PreparedChat>>,
    live: Option<(Arc<ServedExecution>, HubExecution)>,
}

impl Chat {
    fn route(&self) -> Option<HubExecution> {
        let (_, route) = self.live.as_ref()?;
        Some(route.prepared_with(self.prepared.clone()))
    }
}

/// One dial. Even a delayed first request from an old dial must leave the new one in charge.
pub struct ConnectedExecutions {
    worker: Arc<OpenExecutions>,
    link: u64,
}

impl ConnectedExecutions {
    /// Replaces what the chat was prepared with. It starts nothing and publishes nothing.
    pub fn prepare(&self, id: ChatId, chat: Arc<dyn PreparedChat>) -> rrpc::Result<()> {
        let mut executions = self.worker.executions.lock();
        if self.link != executions.link {
            return Err(Error::Disconnected);
        }
        executions.prepare(id, chat)
    }

    /// Each new processing watch needs a fresh report of outstanding commands, even on the same wire. Watching opens a
    /// chat that isn't prepared too, since the hub has to know what one runs before it can plan its next prompt.
    pub fn chat(&self, id: &ChatId, observing: bool) -> rrpc::Result<HubExecution> {
        let mut executions = self.worker.executions.lock();
        if self.link != executions.link {
            return Err(Error::Disconnected);
        }
        let takes = executions.takes;
        if !observing && !executions.chats.contains_key(id) {
            return Err(Error::Unavailable);
        }
        let chat = executions.chats.entry(id.clone()).or_default();
        match &mut chat.live {
            Some((chat, route)) if observing => *route = chat.serving(None),
            Some(_) => {}
            None => {
                let execution = Arc::new(ServedExecution::open(id.clone()));
                // The hub still has to hear that the chat runs nothing, and to have its Stop answered.
                execution.takes_only(takes);
                let route = execution.serving(None);
                chat.live = Some((execution, route));
            }
        }
        chat.route().ok_or(Error::Internal)
    }
}

impl OpenExecutions {
    /// As [`ConnectedExecutions::prepare`] does, whatever's connected.
    #[cfg(any(test, feature = "testing"))]
    pub fn prepare(&self, id: ChatId, chat: Arc<dyn PreparedChat>) -> rrpc::Result<()> {
        self.executions.lock().prepare(id, chat)
    }

    /// Fence handlers that have already looked up a chat before accepting any calls on the next dial.
    pub fn connect(self: &Arc<Self>) -> ConnectedExecutions {
        let mut executions = self.executions.lock();
        executions.link += 1;
        for chat in executions.chats.values_mut() {
            if let Some((chat, route)) = &mut chat.live {
                *route = chat.serving(None);
            }
        }
        ConnectedExecutions { worker: self.clone(), link: executions.link }
    }

    /// Takes no more prompts, for good. What's running goes on, and the hub can still read and stop it.
    pub fn refuse_work(&self) {
        self.executions.lock().takes_only(Takes::Questions);
    }

    /// Takes only Stops for every chat from now on, as [`ServedExecution::close`] does for one.
    pub fn close(&self) {
        self.executions.lock().takes_only(Takes::Stops);
    }

    /// Once every chat is closed, resolves when no agent of theirs is left, or none that anything can wait for.
    ///
    /// # Errors
    ///
    /// Nothing saw some agent exit, so it may still be running.
    pub async fn exited(&self) -> Result<(), String> {
        let mut left = Ok(());
        for chat in self.all() {
            if let Err(error) = chat.exited().await {
                warn!(name: "execution.agent_left", chat = %chat.id(), %error, "An agent wasn't seen to exit");
                left = Err(format!("an agent wasn't seen to exit: {error}"));
            }
        }
        left
    }

    /// Once every chat is closed, resolves when the hub has recorded all that each did. One that can't publish the
    /// rest has said so in the log, and isn't waited for.
    pub async fn recorded(&self) {
        for chat in self.all() {
            let _unpublished = chat.recorded().await;
        }
    }

    /// Resolves when the hub has recorded all that each has published so far.
    #[cfg(any(test, feature = "testing"))]
    pub async fn flushed(&self) -> rrpc::Result<()> {
        for chat in self.all() {
            chat.flushed().await?;
        }
        Ok(())
    }

    /// Each ends by itself, so waiting for them in turn holds none of them up.
    fn all(&self) -> Vec<Arc<ServedExecution>> {
        let executions = self.executions.lock();
        executions.chats.values().filter_map(|chat| chat.live.as_ref().map(|(chat, _)| chat.clone())).collect()
    }
}
