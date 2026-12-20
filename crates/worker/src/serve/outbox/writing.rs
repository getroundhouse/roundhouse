use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use protocol::capability::{Keeper, Report};
use protocol::model::SessionId;
use protocol::tail::{StreamDelta, Tail};
use protocol::worker::WorkerFrame;
use tokio::sync::{Mutex, OwnedSemaphorePermit, mpsc};

#[derive(Default)]
pub(crate) struct Outbox(pub(super) Mutex<Inner>);

#[derive(Debug)]
pub(crate) struct Outgoing {
    pub(crate) frame: Arc<WorkerFrame>,
    pub(crate) written: Option<OwnedSemaphorePermit>,
}

impl From<Arc<WorkerFrame>> for Outgoing {
    fn from(frame: Arc<WorkerFrame>) -> Self {
        Self { frame, written: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HubConnection(u64);

#[derive(Default)]
pub(super) struct Inner {
    pub(super) hub: Option<mpsc::Sender<Outgoing>>,
    pub(super) connection: Option<HubConnection>,
    pub(super) connections: u64,
    pub(super) keeping: bool,
    /// The number the last frame kept was given. The first is 1.
    pub(super) numbered: u64,
    /// What the hub hasn't said it recorded, oldest first.
    pub(super) kept: VecDeque<(u64, Arc<WorkerFrame>)>,
    pub(super) writing: Writing,
}

impl Outbox {
    /// Numbers and keeps `frame` first if the hub asked, under one lock, so frames reach the hub in the order they were
    /// numbered.
    pub(crate) async fn send(&self, frame: WorkerFrame) {
        self.send_holding(frame, None).await;
    }

    /// Holds `written` until the frame has been written, or there's no hub to write it to.
    pub(crate) async fn send_holding(&self, mut frame: WorkerFrame, written: Option<OwnedSemaphorePermit>) {
        let mut inner = self.0.lock().await;
        let number = inner.keeping.then(|| number_of(&mut frame)).flatten().map(|seq| {
            inner.numbered += 1;
            *seq = Some(inner.numbered);
            inner.numbered
        });
        inner.writing.note(&frame);
        let frame = Arc::new(frame);
        if let Some(number) = number {
            inner.kept.push_back((number, frame.clone()));
        }
        inner.write(Outgoing { frame, written }).await;
    }

    pub(crate) async fn connection(&self) -> Option<HubConnection> {
        self.0.lock().await.connection
    }

    /// Never numbered or kept, and sent only while the hub connected is still `connection`. False once it isn't.
    pub(crate) async fn send_to(
        &self,
        connection: HubConnection,
        frame: WorkerFrame,
        written: impl Into<Option<OwnedSemaphorePermit>>,
    ) -> bool {
        let mut inner = self.0.lock().await;
        if inner.connection != Some(connection) {
            return false;
        }
        inner.write(Outgoing { frame: Arc::new(frame), written: written.into() }).await;
        inner.connection == Some(connection)
    }

    /// Lets go of every frame through the one numbered `through`.
    pub(crate) async fn received(&self, through: u64) {
        let mut inner = self.0.lock().await;
        while inner.kept.front().is_some_and(|(number, _)| *number <= through) {
            inner.kept.pop_front();
        }
    }

    /// Sends `hub` whatever is kept, oldest first, then what each agent is writing, then each frame as it's sent.
    pub(crate) async fn attach(&self, hub: mpsc::Sender<Outgoing>, keeping: bool) {
        let mut inner = self.0.lock().await;
        inner.keeping = keeping;
        let mut catching_up = Vec::with_capacity(inner.kept.len());
        for (_, frame) in &mut inner.kept {
            if let WorkerFrame::AgentEvent { timing: Some(time), .. }
            | WorkerFrame::AgentReport { timing: Some(time), .. } = Arc::make_mut(frame)
            {
                time.replayed = true;
            }
            catching_up.push(frame.clone());
        }
        catching_up.extend(inner.writing.frames().map(Arc::new));
        for frame in catching_up {
            if hub.send(frame.into()).await.is_err() {
                return;
            }
        }
        inner.hub = Some(hub);
        inner.connections += 1;
        inner.connection = Some(HubConnection(inner.connections));
    }

    pub(crate) async fn detach(&self) {
        let mut inner = self.0.lock().await;
        inner.hub = None;
        inner.connection = None;
    }
}

impl Inner {
    async fn write(&mut self, outgoing: Outgoing) {
        if let Some(hub) = &self.hub
            && hub.send(outgoing).await.is_err()
        {
            self.hub = None;
            self.connection = None;
        }
    }
}

#[derive(Default)]
pub(super) struct Writing(pub(super) HashMap<SessionId, Tail>);

impl Writing {
    pub(super) fn note(&mut self, frame: &WorkerFrame) {
        match frame {
            WorkerFrame::AgentDelta { session_id, run, delta } => {
                let delta = StreamDelta { run: Some(*run), ..delta.clone() };
                self.change(session_id, |tail| tail.apply(&delta));
            }
            WorkerFrame::AgentEvent { session_id, run, body, .. } => {
                self.change(session_id, |tail| tail.on_agent_event(*run, body));
            }
            WorkerFrame::AgentRetrying { session_id, run, retrying } => {
                self.change(session_id, |tail| tail.retrying(*run, *retrying));
            }
            // Kept until the adapter closes its wait, so a hub that connects meanwhile has the line too.
            WorkerFrame::AgentReport { session_id, run, report: Report::Covering(line), .. } => {
                self.change(session_id, |tail| tail.covering(*run, line.clone()));
            }
            WorkerFrame::AgentReport { session_id, run, report: Report::Covered { wait }, .. } => {
                self.change(session_id, |tail| tail.covered(*run, *wait));
            }
            WorkerFrame::AgentReport { .. }
            | WorkerFrame::AgentTail { .. }
            | WorkerFrame::Reply { .. }
            | WorkerFrame::Ask { .. }
            | WorkerFrame::Branches { .. }
            | WorkerFrame::ChildBranches { .. }
            | WorkerFrame::Changes { .. }
            | WorkerFrame::Terminal { .. }
            | WorkerFrame::TerminalPicture { .. } => {}
        }
    }

    /// Keeps a session's tail only while something is being written in it, so an idle session costs nothing.
    pub(super) fn change(&mut self, session_id: &SessionId, change: impl FnOnce(&mut Tail)) {
        if let Some(tail) = self.0.get_mut(session_id) {
            change(tail);
            if tail.holds_nothing() {
                self.0.remove(session_id);
            }
            return;
        }
        let mut tail = Tail::default();
        change(&mut tail);
        if !tail.holds_nothing() {
            self.0.insert(session_id.clone(), tail);
        }
    }

    /// Each session's oldest run first.
    pub(super) fn frames(&self) -> impl Iterator<Item = WorkerFrame> + '_ {
        self.0.iter().flat_map(|(session_id, tail)| {
            let of_run = |run| WorkerFrame::AgentTail { session_id: session_id.clone(), run, tail: tail.of_run(run) };
            tail.runs().into_iter().map(of_run)
        })
    }
}

fn number_of(frame: &mut WorkerFrame) -> Option<&mut Option<u64>> {
    match frame {
        WorkerFrame::AgentEvent { seq, .. } => Some(seq),
        WorkerFrame::AgentReport { report, seq, .. } if kept(report.keeper()) => Some(seq),
        // Not recorded: each is only for the hub there, or is asked, read or sent again for each hub that connects.
        WorkerFrame::AgentDelta { .. }
        | WorkerFrame::AgentRetrying { .. }
        | WorkerFrame::AgentReport { .. }
        | WorkerFrame::AgentTail { .. }
        | WorkerFrame::Reply { .. }
        | WorkerFrame::Ask { .. }
        | WorkerFrame::Branches { .. }
        | WorkerFrame::ChildBranches { .. }
        | WorkerFrame::Changes { .. }
        | WorkerFrame::Terminal { .. }
        | WorkerFrame::TerminalPicture { .. } => None,
    }
}

fn kept(keeper: Keeper) -> bool {
    match keeper {
        Keeper::Log | Keeper::Session | Keeper::Account => true,
        Keeper::Shown | Keeper::Answer => false,
    }
}
