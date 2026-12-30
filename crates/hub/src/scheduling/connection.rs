use std::future::pending;
use std::pin::Pin;
use std::sync::{Arc, Weak};

use protocol::model::ChatId;
use protocol::worker::executions::ExecutionsClient;
use rrpc::{Cursor, ProcessedWatch};
use tokio::sync::{mpsc, oneshot, watch};

use super::dispatch::{Sent, SentCommand};
use super::link::{self, Link, Lost};
use super::owner::Change;
use super::preview::Preview;
use crate::chat::Transcript;
use crate::hub::{Hub, WorkerDial};
use crate::tool_servers::ServersAsSent;
use crate::worker_link::{WorkerLink, WorkerLinkId};

type Opening = Pin<Box<dyn Future<Output = Result<ProcessedWatch, Lost>> + Send>>;

/// An admitted worker can already speak for a chat before its workspace holds the link.
pub(super) struct Connecting {
    pub(super) id: WorkerLinkId,
    client: ExecutionsClient,
    worker: Option<WorkerDial>,
    build: Option<String>,
    tool_servers: Option<watch::Receiver<ServersAsSent>>,
}

impl Connecting {
    pub(super) fn on(link: &WorkerLink, client: ExecutionsClient) -> Self {
        Self {
            id: link.id(),
            client,
            worker: Some(link.dial()),
            build: link.said_build().map(str::to_owned),
            tool_servers: Some(link.tool_servers()),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(super) fn standalone(id: WorkerLinkId, client: ExecutionsClient) -> Self {
        Self { id, client, worker: None, build: None, tool_servers: None }
    }
}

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
    worker: Option<WorkerDial>,
    /// Those the worker has, as the hub sent them.
    tool_servers: Option<watch::Receiver<ServersAsSent>>,
    lost: oneshot::Sender<Lost>,
    delivery: Option<Sent>,
    control: Option<Sent>,
    stop: Option<Sent>,
}

impl Connection {
    pub(super) fn open(
        chat: ChatId,
        cursor: Result<Option<Cursor>, Lost>,
        connecting: Connecting,
        hub: Option<&Arc<Hub>>,
        transcript: Arc<Transcript>,
        lost: oneshot::Sender<Lost>,
    ) -> Self {
        let (send, records) = mpsc::channel(1);
        let Connecting { id, client, worker, build, tool_servers } = connecting;
        let link = Link { id, client, watch: None };
        let hub = hub.map_or_else(Weak::new, Arc::downgrade);
        let opening = Box::pin(link::open(chat.clone(), cursor, link.client.clone(), send, hub));
        let preview = Preview::start(chat, link.client.clone(), transcript);
        let commands = Commands { worker, tool_servers, lost, delivery: None, control: None, stop: None };
        Self { link, opening, records, preview, build, commands: Some(commands) }
    }

    /// The workspace can stop using the link before the worker closes it.
    pub(super) fn link(&self) -> Option<&Link> {
        let commands = self.commands.as_ref()?;
        if commands.worker.as_ref().is_some_and(|worker| !worker.is_open()) {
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
