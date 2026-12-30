use std::future::pending;
use std::sync::Arc;

use hub_scheduling::{InMemory, PreparedFor, Stream, Work};
use parking_lot::Mutex;
use protocol::model::AgentDescription;
use protocol::prompt::ModelSelection;
use tokio::sync::{mpsc, oneshot, watch};
use tracing::{Instrument, Span};

use super::connection::Connection;
use super::dispatch::{Dispatch, SentCommand};
use super::errands::{Done, Errands, Wanted};
use super::handle::{Ask, SchedulerHandle};
use super::link::{self, Lost};
use super::residency::{Admission, Running};
use super::tool_servers::RunServers;
use crate::chat::{Announcer, Transcript};
use crate::hub::{ChatKey, ChatToolServers, Registration, ToPrepare};
use crate::spans;
use crate::store::{Report, Store, StoreError};
use crate::worker_link::WorkerLinkId;

/// Callers wait past this many. Each only has to be saved.
const ASKS: usize = 16;

/// This task owns every scheduling decision and commits each worker event before acknowledging it.
struct Owner {
    work: watch::Sender<Work>,
    dispatch: Dispatch,
    worker: Option<Connection>,
    latest: Option<WorkerLinkId>,
    registration: Registration,
    settled: bool,
    woken: watch::Receiver<()>,
    observed: Arc<Mutex<(InMemory, Stream)>>,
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

pub(crate) async fn prepare(
    store: Arc<Store>,
    chat: ChatKey,
    transcript: Arc<Transcript>,
    agents: Arc<[AgentDescription]>,
    mut workspace: crate::lifecycle::Observer,
) -> Result<impl FnOnce(Registration) -> (Running, SchedulerHandle), StoreError> {
    let id = chat.chat_id.clone();
    let (dispatch, refresh, announcer) = blocking(move || {
        let (mut dispatch, refresh) = Dispatch::open(store.clone(), id, agents)?;
        let agent = dispatch.chat.read(&store)?.conversation.agent;
        Ok::<_, StoreError>((dispatch, refresh, Announcer::new(chat, agent)))
    })
    .await?;
    Ok(move |registration: Registration| {
        let mut errands = Errands::default();
        // Only a previous execution needs refreshing. An unused chat can be deleted before the hub
        // acknowledges the worker's initial reports, leaving the worker waiting for them at shutdown.
        if refresh && let Some(hub) = registration.hub() {
            errands.look_for_a_worker(hub, dispatch.chat.id.clone());
        }
        let (asks, asked) = mpsc::channel(ASKS);
        let (end, ending) = watch::channel(());
        let (admission, first, woken) = Admission::new(asks);
        let (work, activity) = watch::channel(Work::default());
        let observed = Arc::new(Mutex::new((InMemory::default(), Stream::Disconnected)));
        let running = Running::new(activity, end, admission.clone(), dispatch.agents.clone(), observed.clone());
        let span = spans::chat(&announcer.chat().workspace_id, &announcer.chat().chat_id);
        let owner = Owner {
            work,
            dispatch,
            worker: None,
            latest: None,
            registration,
            settled: false,
            woken,
            observed,
            transcript,
            announcer,
            errands,
            servers: RunServers::default(),
        };
        // A prompt or Stop may already be saved, with no worker or caller to wake the chat.
        workspace.view.mark_changed();
        tokio::spawn(owner.run(asked, ending, admission, workspace).instrument(span));
        (running, first)
    })
}

impl Owner {
    async fn run(
        mut self,
        mut asked: mpsc::Receiver<Ask>,
        mut ending: watch::Receiver<()>,
        admission: Arc<Admission>,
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
                _ = self.woken.changed() => Change::Progress,
                ask = asked.recv() => match ask {
                    Some(ask) => Change::Asked(ask),
                    None => return,
                },
                () = admission.unused(), if self.settled && !asked.is_closed() && asked.is_empty() => {
                    if admission.release(&mut asked, &self.woken, &workspace) {
                        return;
                    }
                    continue;
                }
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
                let decided = self.update(change);
                self.observe_work();
                if let Some(done) = decided {
                    let _ = done.send(());
                }
                self
            })
            .await;
            self.tell().await;
            if recorded && workspace.view.borrow().stopping() {
                workspace.recorded.notify_one();
            }
        }
    }

    fn observe_work(&mut self) {
        let stream = link::stream_of(self.worker.as_ref().and_then(Connection::link), &self.dispatch.memory);
        let changed = {
            let mut observed = self.observed.lock();
            let changed = observed.1 != stream || observed.0 != self.dispatch.memory;
            if changed {
                observed.0.clone_from(&self.dispatch.memory);
                observed.1 = stream;
            }
            changed
        };
        if changed {
            self.dispatch.store.chat_changed(&self.dispatch.chat.id);
        }
        let work = match self.dispatch.chat.read(&self.dispatch.store) {
            Ok(saved) => {
                self.announcer.observe(saved);
                saved.work(stream)
            }
            Err(_) => Work::default(),
        };
        if *self.work.borrow() != work {
            self.work.send_replace(work);
            if let Some(hub) = self.registration.hub() {
                hub.work_changed();
            }
        }
    }

    fn update(&mut self, change: Change) -> Option<oneshot::Sender<()>> {
        let mut decided = None;
        match change {
            Change::Asked(ask) => decided = self.asked(ask),
            Change::Record(record) => {
                self.settled = false;
                self.record(record);
                // Only the watch can say when replay has caught up.
                return None;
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
                if !self.dispatch.memory.awaits(&command) {
                    return None;
                }
                self.disconnect(Lost::Command(error));
            }
            Change::Errand(done) => self.finished(done),
        }
        self.decide();
        self.dispatch.show_committed(&self.transcript);
        decided
    }

    fn record(&mut self, link::Record { event, saved }: link::Record) {
        let Some(worker) = &self.worker else { return };
        let recorded = self.dispatch.record(&event, worker.build.as_deref());
        if let Ok(report) = &recorded {
            if *report != Report::Repeated {
                worker.preview.recording(&event);
            }
            self.dispatch.show_committed(&self.transcript);
            worker.preview.committed(event.position);
        }
        let _ = saved.send(recorded.map(drop));
    }

    fn asked(&mut self, ask: Ask) -> Option<oneshot::Sender<()>> {
        match ask {
            Ask::Change(change) => change(&mut self.dispatch, self.worker.as_ref().and_then(Connection::link)),
            Ask::Connect(connecting, lost) => {
                let link = connecting.id;
                // A caller can have waited behind a newer dial, even one that's since gone away.
                if self.latest.is_some_and(|latest| link < latest || link == latest && self.worker.is_some()) {
                    // The other caller owns recovery. Closing this receiver asks for no retry.
                    return None;
                }
                self.latest = Some(link);
                self.dispatch.disconnected();
                let (chat, cursor) = (self.dispatch.chat.id.clone(), self.dispatch.cursor());
                let (hub, transcript) = (self.registration.hub(), self.transcript.clone());
                self.worker = Some(Connection::open(chat, cursor, connecting, hub.as_ref(), transcript, lost));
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
            && let Some((_, _, asked)) = &step.to_prepare
            && asked.files.is_empty()
            && let Ok(facts) = self.dispatch.facts_on(link)
            && asked.agent == facts.saved.conversation.agent
            && let Some((what, selection, _)) = step.to_prepare.take()
        {
            self.dispatch.prepared(what, selection, None);
            decided = self.dispatch.decide(link);
        }
        if let Err(lost) = decided {
            self.disconnect(lost);
            decided = self.dispatch.decide(None);
        }
        let Ok(decided) = decided else {
            self.settled = false;
            return;
        };
        let super::dispatch::Decided { sent, settled, needs_a_worker, to_prepare } = decided;
        // Only this task knows how far a reply was read out before its connection closed.
        self.settled = settled && self.dispatch.chat.read_through().is_none();
        if let (Some(worker), Some(sent)) = (&mut self.worker, sent) {
            if let Some((_, servers)) = worker.servers()
                && sent.command != SentCommand::Stop
            {
                self.servers.launching_with(&servers.borrow());
            }
            worker.sent(sent);
        }
        self.ask_the_hub(needs_a_worker, to_prepare);
    }

    fn look_at_servers(&mut self) {
        let (Some(hub), Some(worker)) = (self.registration.hub(), &mut self.worker) else { return };
        let Some((link, servers)) = worker.servers() else { return };
        let now = servers.borrow_and_update().clone();
        let said = hub.observation_value::<ChatToolServers>(self.announcer.chat()).unwrap_or_default();
        self.servers.look(&mut self.dispatch, link, &now, &said);
    }

    /// Clients hear of each commit in order, once the transcript shows it. This waits for no other chat.
    async fn tell(&mut self) {
        let Some(hub) = self.registration.hub() else { return };
        if let Some(committed) = self.dispatch.chat.take_committed() {
            if committed.turn_started {
                self.transcript.turn_started();
            }
            let link = self.worker.as_ref().and_then(Connection::link).map(|link| link.id);
            self.announcer.committed(&hub, committed, link).await;
        }
        if let Some(looked) = self.servers.take_looked() {
            let chat = self.announcer.chat().clone();
            hub.observation_worked_out_again::<ChatToolServers>(chat, |said| looked.mark(said)).await;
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
