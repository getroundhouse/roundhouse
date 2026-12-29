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
use crate::worker_link::WorkerLink;

type Opening = Pin<Box<dyn Future<Output = Result<ProcessedWatch, Lost>> + Send>>;

/// Replacing a connection drops every way the old worker could still reach this chat.
pub(super) struct Connection {
    link: Link,
    opening: Opening,
    records: mpsc::Receiver<link::Record>,
    pub(super) preview: Preview,
    /// The worker's.
    pub(super) build: Option<String>,
    commands: Option<Commands>,
}

struct Commands {
    // Standalone schedulers in tests have no workspace worker.
    worker: Option<Weak<WorkerLink>>,
    /// Those the worker has, as the hub sent them.
    tool_servers: Option<watch::Receiver<ServersAsSent>>,
    lost: oneshot::Sender<Lost>,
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
        let worker = hub.map(|_| held.as_ref().map_or_else(Weak::new, Arc::downgrade));
        let tool_servers = held.map(|held| held.tool_servers());
        let hub = hub.map_or_else(Weak::new, Arc::downgrade);
        let opening = Box::pin(link::open(chat.clone(), cursor, link.client.clone(), send, hub));
        let preview = Preview::start(chat, link.client.clone(), transcript);
        let commands = Commands { worker, tool_servers, lost, delivery: None, control: None, stop: None };
        Self { link, opening, records, preview, build, commands: Some(commands) }
    }

    /// The workspace can stop using the link before the worker closes it.
    pub(super) fn link(&self) -> Option<&Link> {
        let commands = self.commands.as_ref()?;
        if let Some(worker) = &commands.worker
            && !worker.upgrade()?.is_open()
        {
            return None;
        }
        Some(&self.link)
    }

    /// The worker can still be waiting for acknowledgements while its connection is being replaced or stopped.
    pub(super) fn failed(&mut self, why: Lost) {
        if let Some(commands) = self.commands.take() {
            let _ = commands.lost.send(why);
        }
    }

    pub(super) fn servers(&mut self) -> Option<(&Link, &mut watch::Receiver<ServersAsSent>)> {
        Some((&self.link, self.commands.as_mut()?.tool_servers.as_mut()?))
    }

    /// The outcome permits another command of this kind. Its predecessor's receipt no longer matters.
    pub(super) fn sent(&mut self, sent: Sent) {
        let Some(commands) = &mut self.commands else { return };
        match sent.command {
            SentCommand::Deliver(_) => commands.delivery = Some(sent),
            SentCommand::Control(_) => commands.control = Some(sent),
            SentCommand::Stop => commands.stop = Some(sent),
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
            command = Commands::next(&mut self.commands) => command,
        }
    }
}

impl Commands {
    async fn next(commands: &mut Option<Self>) -> Change {
        let Some(commands) = commands else { return pending().await };
        tokio::select! {
            () = changed(&mut commands.tool_servers) => Change::Progress,
            failed = failure(&mut commands.delivery) => failed,
            failed = failure(&mut commands.control) => failed,
            failed = failure(&mut commands.stop) => failed,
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

/// rRPC already drives the command. A failed call leaves admission unknown.
async fn failure(slot: &mut Option<Sent>) -> Change {
    if let Some(sent) = slot {
        let result = (&mut sent.reply).await;
        if let (Some(sent), Err(error)) = (slot.take(), result) {
            return Change::CommandFailed(sent.command, error);
        }
    }
    pending().await
}
