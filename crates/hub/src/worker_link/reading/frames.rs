use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::client::{ApiError, ErrorCode, Outcome, error_chain};
use protocol::frame;
use protocol::model::{InstanceId, RunId, SessionId, WorkspaceId};
use protocol::tail::Tail;
use protocol::worker::{AskAnswer, AskId, RunningAgent, WorkerAsk, WorkerFrame};
use providers::Provider;
use tracing::{Instrument as _, debug, error_span, info, warn};

use super::super::{Serves, WorkerLink};
use crate::error::JsonProblem;
use crate::frames::FrameReader;
use crate::hub::Hub;
use crate::session::Item;

pub(in crate::worker_link) fn unreadable_reply(error: &serde_json::Error) -> ApiError {
    ApiError::new(
        ErrorCode::Worker,
        format!("a reply from the worker this hub can't read: {}", JsonProblem::from(error)),
    )
}

/// Answers the worker's ask on a spawned task, since answering can take a call to the worker, whose reply comes the
/// way the ask did.
fn start_answering(
    hub: &Arc<Hub>,
    link: &Arc<WorkerLink>,
    workspace_id: &WorkspaceId,
    id: AskId,
    session_id: SessionId,
    ask: WorkerAsk,
    operation_id: Option<protocol::model::RpcId>,
) {
    let (hub, link, workspace_id) = (hub.clone(), link.clone(), workspace_id.clone());
    let asked = error_span!("ask", %session_id);
    tokio::spawn(
        async move {
            let outcome = hub.answer_invocation(&workspace_id, &link, session_id, ask, operation_id).await.into();
            link.answer(AskAnswer { answer: id, outcome }).await;
        }
        .instrument(asked),
    );
}

/// Refuses an ask from a worker that serves no workspace, whose agents are the only ones the hub answers.
fn refuse_unserved(link: &Arc<WorkerLink>, id: AskId) {
    let refused =
        ApiError::new(ErrorCode::Unsupported, "a worker that builds a base image has no workspace to ask for");
    let link = link.clone();
    tokio::spawn(
        async move { link.answer(AskAnswer { answer: id, outcome: Outcome::Error(refused) }).await }.in_current_span(),
    );
}

/// Refuses an ask this hub can't read, so the agent that called the tool hears why at once.
fn refuse_unreadable(hub: &Hub, link: &Arc<WorkerLink>, id: AskId, error: &serde_json::Error) {
    let outcome = Outcome::Error(hub.unsupported(Some(error)));
    let link = link.clone();
    tokio::spawn(async move { link.answer(AskAnswer { answer: id, outcome }).await }.in_current_span());
}

pub(in super::super) async fn read_frames(
    hub: Arc<Hub>,
    provider: Arc<dyn Provider>,
    link: Arc<WorkerLink>,
    serves: Serves,
    instance_id: InstanceId,
    reader: Box<dyn tokio::io::AsyncRead + Send + Unpin>,
) {
    let mut incoming = FrameReader::new(reader);
    let dialed_again = hub.incoming.workers().dialed_again(&instance_id);
    tokio::pin!(dialed_again);
    loop {
        // The worker's own timer can say its connection has dropped before the hub's does, and it then dials again.
        // That's the worker's word that this connection is no use, so the hub lets go of it for the new one.
        let read = tokio::select! {
            read = incoming.next() => read,
            () = &mut dialed_again, if link.connection_dropped() => {
                info!(name: "worker.dialed_again", %instance_id, "A worker dialed again, so its old connection is let go");
                break;
            }
        };
        let bytes = match read {
            Ok(Some(bytes)) => bytes,
            Ok(None) => break,
            Err(e) => {
                warn!(name: "worker.unread", error = error_chain(&e), "Couldn't read from a worker");
                break;
            }
        };
        let parsed = match frame::decode::<WorkerFrame>(bytes) {
            Ok(parsed) => parsed,
            Err(e) => {
                frame_unread(&hub, &link, bytes, &e);
                continue;
            }
        };
        if let WorkerFrame::Reply { id, outcome } = parsed {
            link.calls.reply(id, outcome.into_result());
            continue;
        }
        take(&hub, &link, &serves, parsed).await;
    }
    connection_ended(&hub, provider.as_ref(), &link, &serves, &instance_id).await;
}

/// Takes what a worker sent that answers no call of the hub's.
async fn take(hub: &Arc<Hub>, link: &Arc<WorkerLink>, serves: &Serves, frame: WorkerFrame) {
    // One that builds a base image has no workspace to tell of and runs no agent, so nothing it sends but its replies
    // is anyone's.
    let Some(workspace_id) = serves.workspace() else {
        if let WorkerFrame::Ask { id, .. } = frame {
            refuse_unserved(link, id);
        }
        return;
    };
    // Taken at once, even while what the worker sends is held, since neither an ask, the branches nor the changes are
    // about which agent a session has.
    if let WorkerFrame::Ask { id, session_id, ask, operation_id } = frame {
        start_answering(hub, link, workspace_id, id, session_id, ask, operation_id);
        return;
    }
    let Some(frame) = hub.branches_frame(workspace_id, link, frame).await else { return };
    let Some(frame) = hub.changes_frame(workspace_id, link, frame).await else { return };
    // Taken at once too, since a terminal isn't an agent's.
    if let WorkerFrame::Terminal { terminal, update } = frame {
        hub.terminal_update(link, terminal, &update);
        return;
    }
    if let WorkerFrame::TerminalPicture { terminal, picture } = frame {
        hub.terminal_picture(link, &terminal, picture);
        return;
    }
    let mut held = link.held.lock().await;
    match held.as_mut() {
        Some(held) => held.push(frame),
        None => route(hub, link, frame).await,
    }
}

/// A newer worker's, as after a rollback.
fn frame_unread(hub: &Hub, link: &Arc<WorkerLink>, bytes: &[u8], e: &serde_json::Error) {
    // A reply from a newer worker ends its call rather than leaving it to wait until the connection closes.
    if let Some(id) = frame::reply_id(bytes) {
        link.calls.reply(id, Err(unreadable_reply(e)));
    } else if let Some(id) = AskId::of_unreadable(bytes) {
        refuse_unreadable(hub, link, id, e);
    } else {
        warn!(
            name: "worker.frame_unread",
            kind = ?e.classify(),
            column = e.column(),
            "Ignoring a worker's frame that didn't parse"
        );
    }
}

async fn connection_ended(
    hub: &Arc<Hub>,
    provider: &dyn Provider,
    link: &Arc<WorkerLink>,
    serves: &Serves,
    instance_id: &InstanceId,
) {
    debug!(name: "worker.connection_ended", %instance_id, "Worker connection ended");
    let dropped = !link.left.load(Ordering::SeqCst) && link.connection_dropped();
    let Some(workspace_id) = serves.workspace() else {
        // Whatever is building the image hears its call fail, and ends the build. No workspace waits for this worker.
        if dropped {
            link.note_dropped();
        }
        link.calls.end();
        link.closed.send_replace(true);
        return;
    };
    // Before its calls fail and it looks closed, so nothing that finds it so finds its workspace not disconnected yet,
    // and starts a worker where this one may be running.
    let disconnecting = if dropped {
        link.note_dropped();
        hub.begin_disconnect(workspace_id, link, instance_id)
    } else {
        None
    };
    // None is sent again over the next connection: what it asked for may have been done, and no request of the worker's
    // is safe to send twice but the few the next link greets the worker with anyway.
    link.calls.end();
    // A worker the hub left running has gone on to the next hub, and nothing of it has gone.
    if dropped {
        // No goodbye, so nothing says the worker has gone: it's waited for, and dials again. Not if the hub has
        // replaced it already, since then the worker has a link again.
        if let Some(newly) = disconnecting {
            hub.worker_disconnected(workspace_id, link, instance_id, newly).await;
        }
    } else if !link.left.load(Ordering::SeqCst) {
        hub.worker_gone(workspace_id, link, provider, instance_id).await;
    }
    // With `send_replace`, because nobody may be waiting yet. A plain `send` with no receivers leaves
    // the value unset, and whoever waits later would wait forever.
    link.closed.send_replace(true);
}

impl WorkerLink {
    pub(crate) async fn release(&self, hub: &Arc<Hub>, running: &[RunningAgent]) {
        let mut held = self.held.lock().await;
        let Some(frames) = held.take() else { return };
        // Before answering which agents are running, the worker sends only nonempty tails. A message may have
        // ended while disconnected, so replace each missing tail with an empty one before any new deltas.
        let sent: HashSet<_> = frames
            .iter()
            .filter_map(|frame| {
                let WorkerFrame::AgentTail { session_id, run, .. } = frame else { return None };
                Some((session_id, *run))
            })
            .collect();
        for agent in running {
            if !sent.contains(&(&agent.session_id, agent.run)) {
                hub.route(&agent.session_id, Item::Tail { run: agent.run, tail: Tail::default() }).await;
            }
        }
        for frame in frames {
            route(hub, self, frame).await;
        }
    }
}

async fn route(hub: &Arc<Hub>, link: &WorkerLink, frame: WorkerFrame) {
    let (session_id, item, seq) = match frame {
        // Taken where they're read.
        WorkerFrame::Reply { .. }
        | WorkerFrame::Ask { .. }
        | WorkerFrame::Branches { .. }
        | WorkerFrame::ChildBranches { .. }
        | WorkerFrame::Changes { .. }
        | WorkerFrame::Terminal { .. }
        | WorkerFrame::TerminalPicture { .. } => return,
        WorkerFrame::AgentEvent { session_id, run, body, raw, attachments, seq, timing } => (
            session_id,
            Item::Event { run, body: Box::new(body), raw, attachments, seq, timing: timing.map(worker_time) },
            seq,
        ),
        WorkerFrame::AgentDelta { session_id, run, delta } => (session_id, Item::Delta { run, delta }, None),
        WorkerFrame::AgentReport { session_id, run, report, seq, timing } => {
            (session_id, Item::Report { run, report, seq, timing: timing.map(worker_time) }, seq)
        }
        WorkerFrame::AgentTail { session_id, run, tail } => (session_id, Item::Tail { run, tail }, None),
        WorkerFrame::AgentRetrying { session_id, run, retrying } => {
            (session_id, Item::Retrying { run, retrying }, None)
        }
    };
    hub.route(&session_id, item).await;
    if let Some(seq) = seq {
        link.acks.routed(&session_id, seq);
    }
}

/// A later launch always has a higher ID. A worker sends what each agent is writing after what it kept, which can make
/// a replaced run's come last.
pub(in super::super) fn newest_runs<'a>(
    frames: impl IntoIterator<Item = &'a WorkerFrame>,
) -> HashMap<SessionId, RunId> {
    let mut runs = HashMap::new();
    for (session_id, run) in frames.into_iter().filter_map(agent_of) {
        let newest = runs.entry(session_id).or_insert(run);
        *newest = (*newest).max(run);
    }
    runs
}

fn agent_of(frame: &WorkerFrame) -> Option<(SessionId, RunId)> {
    match frame {
        WorkerFrame::Reply { .. }
        | WorkerFrame::Ask { .. }
        | WorkerFrame::Branches { .. }
        | WorkerFrame::ChildBranches { .. }
        | WorkerFrame::Changes { .. }
        | WorkerFrame::Terminal { .. }
        | WorkerFrame::TerminalPicture { .. } => None,
        WorkerFrame::AgentEvent { session_id, run, .. }
        | WorkerFrame::AgentDelta { session_id, run, .. }
        | WorkerFrame::AgentReport { session_id, run, .. }
        | WorkerFrame::AgentTail { session_id, run, .. }
        | WorkerFrame::AgentRetrying { session_id, run, .. } => Some((session_id.clone(), *run)),
    }
}

fn worker_time(timing: protocol::event::EventTiming) -> protocol::event::EventTiming {
    protocol::event::EventTiming { clock: protocol::event::EventClock::Worker, ..timing }
}
