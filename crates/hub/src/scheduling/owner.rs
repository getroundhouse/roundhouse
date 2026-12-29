use std::future::pending;
use std::pin::pin;
use std::sync::Arc;

use hub_scheduling::{PreparedFor, SessionView};
use protocol::model::{AgentDescription, SessionId};
use protocol::prompt::ModelSelection;
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tracing::{Instrument, Span};

use super::connection::Connection;
use super::dispatch::{Dispatch, SentCommand};
use super::errands::{Done, Errands, Wanted};
use super::handle::{Ask, SessionHandle};
use super::link::{self, Link, Lost};
use super::tool_servers::RunServers;
use crate::hub::{Registration, SessionToolServers, ToPrepare};
use crate::session::{Announcer, Transcript};
use crate::spans;
use crate::store::{Store, StoreError};
use crate::worker_link::WorkerLinkId;

/// Callers wait past this many. Each only has to be saved.
const ASKS: usize = 16;

/// This task owns every scheduling decision and commits each worker event before acknowledging it.
struct Owner {
    dispatch: Dispatch,
    worker: Option<Connection>,
    latest: Option<WorkerLinkId>,
    registration: Registration,
    keep: Option<mpsc::Sender<Ask>>,
    view: watch::Sender<SessionView>,
    transcript: Arc<Transcript>,
    announcer: Announcer,
    errands: Errands,
    servers: RunServers,
}

pub(super) enum Change {
    Asked(Ask),
    Record(link::Record),
    Progress,
    Workspace(bool),
    /// The connection a reply was being read out on.
    ReadingClosed,
    Lost(Lost),
    CommandFailed(SentCommand, rrpc::Error),
    Errand(Done),
}

/// The task keeps a chat resident until it closes and settles. Callers may keep it longer.
pub(crate) struct Running {
    asks: mpsc::WeakSender<Ask>,
    view: watch::Receiver<SessionView>,
    transcript: Arc<Transcript>,
    end: watch::Sender<()>,
    woken: Arc<Notify>,
}

impl Running {
    pub(crate) fn handle(&self) -> Option<SessionHandle> {
        let asks = self.asks.upgrade()?;
        let (view, transcript, woken) = (self.view.clone(), self.transcript.clone(), self.woken.clone());
        (!asks.is_closed()).then(|| SessionHandle { asks, view, transcript, woken })
    }

    pub(crate) fn finish(&self) {
        self.end.send_replace(());
    }

    pub(crate) async fn finished(&self) {
        let mut view = self.view.clone();
        while view.changed().await.is_ok() {}
    }
}

pub(crate) async fn prepare(
    store: Arc<Store>,
    session: SessionId,
    agents: Arc<[AgentDescription]>,
    mut workspace: crate::lifecycle::Observer,
) -> Result<impl FnOnce(Registration) -> Running, StoreError> {
    let (dispatch, view, transcript, announcer) = blocking(move || {
        let (dispatch, view) = Dispatch::after_a_restart(store.clone(), session.clone(), agents)?;
        let (last_seq, tail) = store.unfinished(&session)?;
        let announcer = Announcer::new(store.get_session(&session)?.session);
        Ok::<_, StoreError>((dispatch, view, Arc::new(Transcript::new(last_seq, tail)), announcer))
    })
    .await?;
    Ok(move |registration: Registration| {
        let mut errands = Errands::default();
        // Only a previous execution needs refreshing. An unused chat can be deleted before the hub
        // acknowledges the worker's initial reports, leaving the worker waiting for them at shutdown.
        if view.stale
            && let Some(hub) = registration.hub()
        {
            errands.look_for_a_worker(hub, dispatch.chat.id.clone());
        }
        let (view, seen) = watch::channel(view);
        let (asks, asked) = mpsc::channel(ASKS);
        let (end, ending) = watch::channel(());
        let woken = Arc::new(Notify::new());
        let running =
            Running { asks: asks.downgrade(), view: seen, transcript: transcript.clone(), end, woken: woken.clone() };
        let keep = Some(asks);
        let span = spans::session(&announcer.chat().workspace_id, &announcer.chat().session_id);
        let owner = Owner {
            dispatch,
            worker: None,
            latest: None,
            registration,
            keep,
            view,
            transcript,
            announcer,
            errands,
            servers: RunServers::default(),
        };
        // A prompt or Stop may already be saved, with no worker or caller to wake the chat.
        workspace.view.mark_changed();
        tokio::spawn(owner.run(asked, ending, woken, workspace).instrument(span));
        running
    })
}

impl Owner {
    async fn run(
        mut self,
        mut asked: mpsc::Receiver<Ask>,
        mut ending: watch::Receiver<()>,
        woken: Arc<Notify>,
        mut workspace: crate::lifecycle::Observer,
    ) {
        let mut watching = true;
        loop {
            let change = tokio::select! {
                _ = ending.changed(), if !asked.is_closed() => {
                    asked.close();
                    self.worker = None;
                    self.errands = Errands::default();
                    self.dispatch.disconnected();
                    continue;
                }
                changed = workspace.view.changed(), if watching => {
                    if changed.is_err() {
                        watching = false;
                        continue;
                    }
                    Change::Workspace(workspace.view.borrow_and_update().stopping())
                }
                ask = asked.recv() => match ask {
                    Some(ask) => Change::Asked(ask),
                    // The last caller can have woken it just before letting go.
                    None if pin!(woken.notified()).enable() => Change::Progress,
                    None => return,
                },
                () = woken.notified() => Change::Progress,
                () = self.dispatch.chat.reading_closed() => Change::ReadingClosed,
                change = async {
                    let Some(worker) = &mut self.worker else { return pending().await };
                    worker.next().await
                } => change,
                done = self.errands.next() => Change::Errand(done),
            };
            let recorded = matches!(
                change,
                Change::Workspace(true) | Change::Record(_) | Change::Asked(Ask::Change(_) | Ask::WorkerGone(_))
            );
            // A write already started must finish before a replacement connection takes over.
            self = blocking(move || {
                self.update(change);
                self.dispatch.show_committed(&self.transcript);
                self
            })
            .await;
            self.tell().await;
            if recorded && workspace.view.borrow().stopping() {
                workspace.recorded.notify_one();
            }
        }
    }

    fn update(&mut self, change: Change) {
        let mut decided = None;
        match change {
            Change::Asked(ask) => decided = self.asked(ask),
            Change::Record(record) => {
                self.record(record);
                // Only the watch can say when replay has caught up.
                return;
            }
            Change::Progress | Change::Workspace(false) => {}
            Change::Workspace(true) => {
                let link = self.worker.as_ref().and_then(Connection::link);
                if let Err(error) = self.dispatch.stop_for_archive(link) {
                    tracing::warn!(name: "workspace.chat_failed", %error, "Couldn’t update the chat");
                }
            }
            Change::ReadingClosed => self.dispatch.reading_closed(),
            Change::Lost(lost) => self.disconnect(lost),
            Change::CommandFailed(command, error) => {
                if !self.dispatch.awaits(&command) {
                    return;
                }
                self.disconnect(Lost::Command(error));
            }
            Change::Errand(done) => self.finished(done),
        }
        self.decide();
        if let Some(done) = decided {
            let _ = done.send(());
        }
    }

    fn record(&mut self, link::Record { event, saved }: link::Record) {
        let Some(worker) = &self.worker else { return };
        worker.preview.recording(&event);
        let recorded = self.dispatch.record(&event, worker.build.as_deref());
        if recorded.is_ok() {
            self.dispatch.show_committed(&self.transcript);
            worker.preview.committed(event.position);
        }
        let _ = saved.send(recorded);
    }

    /// Whoever is to hear once it has decided again.
    fn asked(&mut self, ask: Ask) -> Option<oneshot::Sender<()>> {
        match ask {
            Ask::Change(change) => change(&mut self.dispatch, self.worker.as_ref().and_then(Connection::link)),
            Ask::Reopen(keep, saved) => {
                let reopened = self.dispatch.change_closed(false, None);
                if reopened.is_ok() {
                    self.keep = Some(keep);
                }
                let _ = saved.send(reopened);
            }
            Ask::Connect(link, client, lost) => {
                // A caller can have waited behind a newer dial, even one that's since gone away.
                if self.latest.is_some_and(|latest| link < latest || link == latest && self.worker.is_some()) {
                    // The other caller owns recovery. Closing this receiver asks for no retry.
                    return None;
                }
                self.latest = Some(link);
                self.dispatch.disconnected();
                let (chat, cursor) = (self.dispatch.chat.id.clone(), self.dispatch.cursor());
                let (hub, transcript) = (self.registration.hub(), self.transcript.clone());
                self.worker = Some(Connection::open(
                    chat,
                    cursor,
                    Link { id: link, client, watch: None },
                    hub.as_ref(),
                    transcript,
                    lost,
                ));
            }
            Ask::WorkerGone(saved) => {
                self.worker = None;
                self.dispatch.disconnected();
                let _ = saved.send(self.dispatch.worker_gone());
            }
            #[cfg(any(test, feature = "testing"))]
            Ask::Prepared(prompt, selection) => self.dispatch.prepared(PreparedFor::Prompt(prompt), selection, None),
            #[cfg(any(test, feature = "testing"))]
            Ask::LetGo(done) => {
                (self.worker, self.latest) = (None, None);
                self.dispatch.disconnected();
                let _ = done.send(());
            }
            Ask::Reconsider(decided) => return Some(decided),
        }
        None
    }

    fn finished(&mut self, done: Done) {
        match done {
            Done::Prepared(Wanted { what, selection, link }, login) => {
                if self.worker.as_ref().and_then(Connection::link).is_some_and(|on| on.id == link) {
                    self.dispatch.prepared(what, selection, Some(login));
                }
            }
            Done::Unprepared(what, error) => self.dispatch.unprepared(what, error.message),
            Done::NoWorker(error) => {
                if !self.dispatch.no_worker(error.message)
                    && let Some(hub) = self.registration.hub()
                {
                    self.errands.want_a_worker_later(hub, self.dispatch.chat.id.clone());
                }
            }
        }
    }

    /// After each decision, since it says what the chat waits for.
    fn ask_the_hub(&mut self, needs_a_worker: bool, to_prepare: Option<(PreparedFor, ModelSelection, ToPrepare)>) {
        let Some(hub) = self.registration.hub() else { return };
        let link = || self.worker.as_ref().and_then(Connection::link);
        if needs_a_worker && link().is_none() {
            self.errands.want_a_worker(hub.clone(), self.dispatch.chat.id.clone());
        } else {
            self.errands.needs_no_worker();
        }
        if let Some((what, selection, asked)) = to_prepare
            && let Some(link) = link()
        {
            self.errands.want_prepared(hub, Wanted { what, selection, link: link.id }, asked);
        } else {
            self.errands.needs_nothing_prepared();
        }
    }

    fn disconnect(&mut self, why: Lost) {
        self.dispatch.disconnected();
        if let Some(worker) = &mut self.worker {
            worker.failed(why);
            if !matches!(why, Lost::Command(_)) {
                self.worker = None;
            }
        }
    }

    fn decide(&mut self) {
        self.look_at_servers();
        let link = self.worker.as_ref().and_then(Connection::link);
        let mut decided = self.dispatch.decide(link);
        #[cfg(any(test, feature = "testing"))]
        if self.registration.hub().is_none()
            && let Ok(step) = &mut decided
            && step.view.waiting == Some(hub_scheduling::Waiting::Preparing)
            && let Some((what, selection, _)) = step.to_prepare.take()
        {
            self.dispatch.prepared(what, selection, None);
            decided = self.dispatch.decide(link);
        }
        if let Err(lost) = decided {
            self.disconnect(lost);
            decided = self.dispatch.decide(None);
        }
        let Ok(decided) = decided else { return };
        let super::dispatch::Decided { view, sent, settled_and_closed, needs_a_worker, to_prepare } = decided;
        // Only this task knows how far a reply was read out before its connection closed.
        if settled_and_closed && self.dispatch.chat.read_through().is_none() {
            self.keep.take();
        }
        if let (Some(worker), Some(sent)) = (&mut self.worker, sent) {
            if let Some((_, servers)) = worker.servers()
                && sent.command != SentCommand::Stop
            {
                self.servers.launching_with(&servers.borrow());
            }
            worker.sent(sent);
        }
        self.ask_the_hub(needs_a_worker, to_prepare);
        // The transcript has a prompt before the view stops showing it as queued.
        self.dispatch.show_committed(&self.transcript);
        let changed = self.view.send_if_modified(|shown| {
            let changed = *shown != view;
            *shown = view;
            changed
        });
        if changed && let Some(hub) = self.registration.hub() {
            hub.work_changed();
        }
    }

    fn look_at_servers(&mut self) {
        let (Some(hub), Some(worker)) = (self.registration.hub(), &mut self.worker) else { return };
        let Some((link, servers)) = worker.servers() else { return };
        let now = servers.borrow_and_update().clone();
        let said = hub.observation_value::<SessionToolServers>(self.announcer.chat()).unwrap_or_default();
        self.servers.look(&mut self.dispatch, link, &now, &said);
    }

    /// Clients hear of each commit in order, once the view and the transcript show it. This waits for no other chat.
    async fn tell(&mut self) {
        let Some(hub) = self.registration.hub() else { return };
        if let Some(committed) = self.dispatch.chat.take_committed() {
            if committed.turn_started {
                self.transcript.turn_started();
            }
            self.announcer.committed(&hub, committed).await;
        }
        if let Some(looked) = self.servers.take_looked() {
            let chat = self.announcer.chat().clone();
            hub.observation_worked_out_again::<SessionToolServers>(chat, |said| looked.mark(said)).await;
        }
    }
}

/// In the caller's span. A panic goes on in the caller.
pub(crate) async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let span = Span::current();
    match tokio::task::spawn_blocking(move || span.in_scope(work)).await {
        Ok(done) => done,
        Err(failed) if failed.is_panic() => std::panic::resume_unwind(failed.into_panic()),
        // Only a runtime that's shutting down cancels it, and this task with it.
        Err(_) => pending().await,
    }
}
