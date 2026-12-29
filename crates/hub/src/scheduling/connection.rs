use std::future::pending;
use std::pin::Pin;
use std::sync::{Arc, Weak};

use protocol::model::SessionId;
use rrpc::{Cursor, ProcessedWatch};
use tokio::sync::{mpsc, oneshot, watch};

use super::dispatch::{Sent, SentCommand};
use super::link::{self, Link, Lost};
use super::owner::Change;
use super::preview::Preview;
use crate::hub::Hub;
use crate::session::Transcript;
use crate::tool_servers::ServersAsSent;

type Opening = Pin<Box<dyn Future<Output = Result<ProcessedWatch, Lost>> + Send>>;

/// Replacing a connection drops every way the old worker could still reach this chat.
pub(super) struct Connection {
    pub(super) link: Link,
    opening: Opening,
    records: mpsc::Receiver<link::Record>,
    pub(super) preview: Preview,
    /// The worker's.
    pub(super) build: Option<String>,
    /// Those the worker has, as the hub sent them.
    pub(super) tool_servers: Option<watch::Receiver<ServersAsSent>>,
    lost: Option<oneshot::Sender<Lost>>,
    delivery: Option<Sent>,
    control: Option<Sent>,
    stop: Option<Sent>,
}

impl Connection {
    pub(super) fn open(
        chat: SessionId,
        cursor: Result<Option<Cursor>, Lost>,
        link: Link,
        hub: Option<&Arc<Hub>>,
        transcript: Arc<Transcript>,
        lost: oneshot::Sender<Lost>,
    ) -> Self {
        let (send, records) = mpsc::channel(1);
        let held = hub.and_then(|hub| hub.held_link(link.id));
        let build = held.as_ref().and_then(|held| held.said_build().map(str::to_owned));
        let tool_servers = held.map(|held| held.tool_servers());
        let hub = hub.map_or_else(Weak::new, Arc::downgrade);
        let opening = Box::pin(link::open(chat.clone(), cursor, link.client.clone(), send, hub));
        let preview = Preview::start(chat, link.client.clone(), transcript);
        let lost = Some(lost);
        Self { link, opening, records, preview, build, tool_servers, lost, delivery: None, control: None, stop: None }
    }

    /// Once we've asked for a replacement, no more commands can go on this link.
    pub(super) fn commands(&self) -> Option<&Link> {
        self.lost.as_ref().map(|_| &self.link)
    }

    /// A worker can refuse a command while it waits for acknowledgement of its final reports.
    /// Keep reading until the stream ends or another connection takes over.
    pub(super) fn after_loss(mut self, why: Lost) -> Option<Self> {
        let lost = self.lost.take()?;
        let _ = lost.send(why);
        self.tool_servers = None;
        matches!(why, Lost::Command(_)).then_some(self)
    }

    /// The outcome permits another command of this kind. Its predecessor's receipt no longer matters.
    pub(super) fn sent(&mut self, sent: Sent) {
        match sent.command {
            SentCommand::Deliver(_) => self.delivery = Some(sent),
            SentCommand::Control(_) => self.control = Some(sent),
            SentCommand::Stop => self.stop = Some(sent),
        }
    }

    pub(super) async fn next(&mut self) -> Change {
        let progress = async {
            match &mut self.link.watch {
                Some(watch) => watch.next().await.map(drop).map_err(Lost::Events),
                None => self.opening.as_mut().await.map(|watch| {
                    self.preview.committed(watch.cursor().through);
                    self.link.watch = Some(watch);
                }),
            }
        };
        tokio::select! {
            Some(record) = self.records.recv() => Change::Record(record),
            progress = progress => progress.map_or_else(Change::Lost, |()| Change::Progress),
            () = changed(&mut self.tool_servers) => Change::Progress,
            failed = refusal(&mut self.delivery) => failed,
            failed = refusal(&mut self.control) => failed,
            failed = refusal(&mut self.stop) => failed,
        }
    }
}

async fn changed(servers: &mut Option<watch::Receiver<ServersAsSent>>) {
    if let Some(servers) = servers
        && servers.changed().await.is_ok()
    {
        return;
    }
    pending::<()>().await;
}

/// rRPC already drives the command. Only a refusal can change a scheduling decision.
async fn refusal(slot: &mut Option<Sent>) -> Change {
    if let Some(sent) = slot {
        let result = (&mut sent.reply).await;
        if let (Some(sent), Err(error)) = (slot.take(), result) {
            return Change::Refused(sent.command, error);
        }
    }
    pending().await
}
