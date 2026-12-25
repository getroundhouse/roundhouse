use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{EventBody, ExitReason};
use protocol::model::{
    InstanceId, ProviderName, RunCapabilities, RunId, Seq, SessionId, Workspace, WorkspaceId, WorkspaceStatus,
};
use protocol::worker::RunningAgent;
use providers::ProviderError;
use tokio::task::JoinSet;
use tracing::{Instrument as _, debug, info, warn};

use super::super::Hub;
use super::disconnected_workspaces::Cause;
use crate::error::provider_failed;
use crate::session::{CarriedOver, Item, LiveSession, Progress, Starting};
use crate::spans;
use crate::store::{Judged, Store, StoreError, cancelled_approval};
use crate::worker_link::{WorkerLink, WorkerLinkId};

pub(crate) struct LeftAtWork {
    pub(super) sessions: HashMap<WorkspaceId, Vec<SessionId>>,
    pub(super) workspaces: Vec<Workspace>,
    pub(super) untaken: HashMap<SessionId, Vec<Seq>>,
}

impl LeftAtWork {
    pub(crate) fn read(store: &Store) -> Result<Self, StoreError> {
        let mut sessions: HashMap<_, Vec<_>> = HashMap::new();
        for id in store.active_session_ids()? {
            sessions.entry(store.get_session(&id)?.session.workspace_id).or_default().push(id);
        }
        let workspaces = store.list_workspaces(false)?;
        Ok(Self { sessions, workspaces, untaken: store.untaken_prompts()?.into_iter().collect() })
    }
}

pub(super) enum Carried {
    /// With what interrupting its chats told, as the follow of a start tells of its prompt dropped, for the caller to
    /// send.
    Done(Judged),
    /// Nothing says it's gone, so its workspace is disconnected, and nothing was ended or interrupted.
    NotDialed,
}

type Untaken = Arc<Mutex<HashMap<SessionId, Vec<Seq>>>>;

impl Hub {
    /// Carries on with what an earlier hub left at work. It runs before the hub serves anything, so no session is live
    /// yet. Each workspace's worker is reached on its own, so a slow one holds up only its own sessions.
    pub(crate) async fn carry_on(self: &Arc<Self>, left: LeftAtWork) {
        let LeftAtWork { mut sessions, workspaces, untaken } = left;
        let at_work_by_workspace = sessions.clone();
        // First, so a worker an earlier hub left, which dials again, is admitted.
        self.listen_for_workers().await;
        let untaken: Untaken = Arc::new(Mutex::new(untaken));
        let mut carrying = JoinSet::new();
        // A worker can be running with no session at work, its agents idle, and the hub stops it as it stops, as it
        // would one it started.
        let being_moved: HashSet<WorkspaceId> = workspaces
            .iter()
            .filter(|workspace| matches!(workspace.status, WorkspaceStatus::Archiving | WorkspaceStatus::Restoring))
            .map(|workspace| workspace.id.clone())
            .collect();
        for workspace_id in self.with_workers_running(&workspaces).await {
            let at_work = sessions.remove(&workspace_id).unwrap_or_default();
            let being_moved = being_moved.contains(&workspace_id);
            let span = spans::workspace(&workspace_id);
            carrying
                .spawn(self.clone().carry_on_in(workspace_id, at_work, being_moved, untaken.clone()).instrument(span));
        }
        // What each interruption tells, as of a start's prompt dropped, is sent with every queue as the hub starts.
        for id in sessions.into_values().flatten() {
            let prompts = untaken.lock().remove(&id).unwrap_or_default();
            self.write(move |store| interrupt(store, &id, prompts)).await;
        }
        carrying.join_all().await;
        // Every agent still running has been carried on with, so whatever the rest claimed goes with them. A workspace
        // whose worker hasn't dialed may still have agents running, so its sessions are left as the earlier hub had
        // them.
        self.unkept_observations_gone().await;
        let waiting_for: Vec<SessionId> = {
            at_work_by_workspace
                .iter()
                .filter(|(id, _)| self.disconnected.contains(id))
                .flat_map(|(_, ids)| ids)
                .cloned()
                .collect()
        };
        let running: Vec<SessionId> =
            self.sessions.lock().live.keys().cloned().chain(waiting_for.iter().cloned()).collect();
        self.write(move |store| store.clear_claims_but(&running)).await;
        // A session that wasn't at work, and whose agent isn't running, never will take these.
        let untaken = std::mem::take(&mut *untaken.lock());
        for (id, prompts) in untaken.into_iter().filter(|(id, _)| !waiting_for.contains(id)) {
            self.write(move |store| drop_untaken(store, &id, prompts)).await;
        }
    }

    /// One the hub admitted a dialing worker to, which dials again, or one its provider says a worker serves.
    pub(in super::super) async fn with_workers_running(&self, workspaces: &[Workspace]) -> Vec<WorkspaceId> {
        let mut by_provider: HashMap<&ProviderName, Vec<&Workspace>> = HashMap::new();
        for workspace in workspaces {
            by_provider.entry(&workspace.provider).or_default().push(workspace);
        }
        let (within, mut running) = (self.timers.before_serving, Vec::new());
        let dialed: HashSet<InstanceId> = match self.blocking(Store::instances_with_dialing_workers).await {
            Ok(dialed) => dialed.into_iter().collect(),
            Err(e) => {
                warn!(name: "dialed.unread", error = e.message, "Couldn't read which instances have workers that dial the hub");
                HashSet::new()
            }
        };
        for (name, workspaces) in by_provider {
            let listed = match self.provider(name) {
                Ok(provider) => match tokio::time::timeout(within, provider.workers_running()).await {
                    Ok(Ok(listed)) => Ok(listed),
                    // As every provider answers, since the hub knows their workers by their dialing it.
                    Ok(Err(ProviderError::Unsupported(_))) => Ok(Vec::new()),
                    Ok(Err(e)) => Err(provider_failed(&e)),
                    Err(_) => Err(ApiError::new(ErrorCode::Worker, format!("no answer within {within:?}"))),
                },
                Err(e) => Err(e),
            };
            let listed: HashSet<InstanceId> = match listed {
                Ok(listed) => listed.into_iter().collect(),
                Err(e) => {
                    warn!(
                        name: "recovery.instances_unlisted",
                        provider = %name,
                        error = e.message,
                        "Couldn't list the instances an earlier hub left"
                    );
                    HashSet::new()
                }
            };
            let on_them = workspaces
                .into_iter()
                .filter(|workspace| dialed.contains(&workspace.instance_id) || listed.contains(&workspace.instance_id));
            running.extend(on_them.map(|workspace| workspace.id.clone()));
        }
        running
    }

    /// A worker that hasn't dialed within [`Timers::before_serving`](crate::Timers::before_serving), and that its
    /// provider doesn't say is gone, leaves the workspace disconnected, and the hub serves meanwhile.
    pub(super) async fn carry_on_in(
        self: Arc<Self>,
        workspace_id: WorkspaceId,
        at_work: Vec<SessionId>,
        being_moved: bool,
        untaken: Untaken,
    ) {
        // What it tells, as of a start's prompt dropped, is sent with every queue as the hub starts.
        if let Carried::NotDialed = self.carry_on_workspace(&workspace_id, at_work, being_moved, untaken).await {
            info!(
                name: "recovery.worker_disconnected",
                %workspace_id,
                "The worker an earlier hub left hasn't dialed this one, so it's waited for"
            );
            // Its provider was asked as the hub waited, and didn't say it's gone, so nothing waits for that to be
            // known.
            match self.workspace(&workspace_id).await {
                Ok(workspace) => {
                    self.disconnected.mark(&workspace_id, &workspace.instance_id, Cause::LeftByEarlierHub, true, None);
                    let span = spans::workspace(&workspace_id);
                    tokio::spawn(self.clone().wait_for_worker(workspace_id).instrument(span));
                }
                Err(e) => {
                    warn!(
                        name: "recovery.workspace_unread",
                        %workspace_id,
                        error = e.message,
                        "Couldn't read a workspace whose worker hasn't dialed, so it isn't waited for"
                    );
                }
            }
        }
    }

    pub(super) async fn carry_on_workspace(
        self: &Arc<Self>,
        workspace_id: &WorkspaceId,
        at_work: Vec<SessionId>,
        being_moved: bool,
        untaken: Untaken,
    ) -> Carried {
        let take = |id: &SessionId| untaken.lock().remove(id).unwrap_or_default();
        let (link, running) = match self.worker_left_running(workspace_id).await {
            Ok(reached) => reached,
            Err(e) if e.code == ErrorCode::Unavailable => return Carried::NotDialed,
            Err(e) => {
                warn!(
                    name: "recovery.worker_unreached",
                    %workspace_id,
                    error = e.message,
                    "The worker couldn't be reached, so its sessions are interrupted"
                );
                // Each chat whose agent was on a connection that dropped is told it's lost, as it is when a worker's
                // found gone as the hub runs, and one that's recorded it is interrupted no more.
                let lost = self.tell_agents_lost(workspace_id).await;
                let mut told = Judged::default();
                for id in at_work {
                    let prompts = take(&id);
                    if !lost.contains(&id) {
                        told.extend(self.interrupt_session(id, prompts).await);
                    }
                }
                return Carried::Done(told);
            }
        };
        self.stop_setup_left_running(workspace_id, &link).await;
        // A session whose agent has gone since the earlier hub did, but said so to its worker, carries on with it too,
        // so what it said is taken as that agent's, such as the end of its turn and its exit.
        let said = link.held_runs().await;
        let (mut gone, mut told) = (Vec::new(), Judged::default());
        for id in &at_work {
            let running_agent = running.iter().find(|agent| agent.session_id == *id);
            if let Some(run) = running_agent.map(|agent| agent.run).or_else(|| said.get(id).copied()) {
                if running_agent.is_none() {
                    gone.push(id.clone());
                }
                let claims = running_agent.map(RunningAgent::claims);
                self.carry_on_session(id, link.id, run, take(id), claims).await;
            } else {
                told.extend(self.interrupt_session(id.clone(), take(id)).await);
            }
        }
        // An agent idle as the earlier hub went is still running too.
        for agent in running.iter().filter(|agent| !at_work.contains(&agent.session_id)) {
            let claims = Some(agent.claims());
            self.carry_on_session(&agent.session_id, link.id, agent.run, take(&agent.session_id), claims).await;
        }
        self.take_up_lines(&link, &running).await;
        let terminals = self.carry_on_terminals(workspace_id, &link).await;
        // After what its worker said, so an agent that said it exited isn't said to have gone twice.
        for id in gone {
            self.route(&id, Item::AgentLost { link: link.id, reason: ExitReason::HubRestart }).await;
        }
        let (agents, build) = (running.len(), link.build());
        info!(
            name: "recovery.worker_connected",
            %workspace_id,
            agents,
            terminals,
            build,
            "Connected again to the worker"
        );
        self.clone().keep_or_end(workspace_id.clone(), link, terminals > 0, being_moved).await;
        Carried::Done(told)
    }

    async fn take_up_lines(self: &Arc<Self>, link: &WorkerLink, running: &[RunningAgent]) {
        // Answers recorded while ingesting the released requests already have a delivery on this link.
        let lines: Vec<_> = running
            .iter()
            .filter_map(|agent| {
                let live = self.sessions.lock().live.get(&agent.session_id).cloned()?;
                Some((agent, live.last_seq(), live))
            })
            .collect();
        link.release(self, running).await;
        for (agent, through, live) in lines {
            live.take_up_line(through, agent.unread.clone(), agent.approvals.clone()).await;
        }
    }

    async fn keep_or_end(
        self: Arc<Self>,
        workspace_id: WorkspaceId,
        link: Arc<WorkerLink>,
        has_terminals: bool,
        being_moved: bool,
    ) {
        let has_sessions = self.sessions.lock().live.values().any(|session| session.workspace_id == workspace_id);
        if has_sessions || has_terminals {
            link.keep();
            // Its watch of the branches goes on from the earlier hub, but sends only what changes, and what it sent
            // while there was no hub is lost, so asking again has it send what they are now.
            match self.ready_workspace(&workspace_id).await {
                Ok(ready) => self.watch_branches(&ready, &link).await,
                Err(e) => {
                    debug!(
                        name: "recovery.branches_unwatched",
                        %workspace_id,
                        error = e.message,
                        "Couldn't watch the branches of a worker carried on with"
                    );
                }
            }
            if link.is_another_build(self.build) {
                self.replace_once_idle(workspace_id, link).await;
            }
        } else if being_moved {
            // Only this worker can say how far that got while it's still at it, so it's kept for the hub to ask once
            // it's serving, as [`Hub::settle_moves`] says.
            link.keep();
        } else {
            self.end_left_running(workspace_id, Some(link));
        }
    }

    /// `claims` go on the session's record, in a write outside any event, which repairs a record that lacks them. One
    /// that has gone since says none, and the record keeps what it held, since a hub that stops records no exit.
    pub(super) async fn carry_on_session(
        self: &Arc<Self>,
        id: &SessionId,
        link: WorkerLinkId,
        run: RunId,
        untaken: Vec<Seq>,
        claims: Option<RunCapabilities>,
    ) {
        let owned = id.clone();
        let read = self
            .blocking(move |store| {
                if let Some(claims) = &claims {
                    store.set_claims(&owned, claims)?;
                }
                Ok((Starting::read(store, &owned)?, store.recorded_from_worker(&owned)?))
            })
            .await;
        let started = read.and_then(|(starting, recorded)| {
            let carried = CarriedOver { link, run, recorded, untaken };
            let capabilities = starting.stored.session.agent_capabilities.clone();
            let live = self.sessions.lock().keep(id, || LiveSession::start(self, starting, Some(carried.clone())))?;
            // One a client followed before its worker dialed was made with no agent, and takes this one now.
            live.carry_on_with(carried, capabilities);
            Ok(live)
        });
        match started {
            // The run keeps the tool servers it said it has, as it did under the earlier hub.
            Ok(live) => live.run_keeps_its_tool_servers(self, run).await,
            Err(e) => {
                warn!(
                    name: "recovery.session_failed",
                    session_id = %id,
                    error = e.message,
                    "Couldn't carry on with a session"
                );
            }
        }
    }

    /// Returns what `change` did, or the default where it couldn't record it.
    pub(super) async fn write<T: Default + Send + 'static>(
        &self,
        change: impl FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
    ) -> T {
        self.blocking(change).await.unwrap_or_else(|e| {
            warn!(name: "recovery.unrecorded", error = e.message, "Couldn't record what an earlier hub left");
            T::default()
        })
    }
}

/// A session whose only work was a wait, which the hub keeps, had nothing cut off, so it stays at work in the
/// background, and its agent is started again once the wait ends. It records only the hub's own events, so it starts
/// from no failures in a row. Returns what dropping a start's prompt told.
pub(super) fn interrupt(store: &Store, id: &SessionId, untaken: Vec<Seq>) -> Result<Judged, StoreError> {
    let open_approvals = store.open_approvals(id)?;
    let session = store.get_session(id)?.session;
    let mut progress = Progress::recorded(&session, &open_approvals, None, untaken.clone(), None);
    let mut told = drop_untaken_in(store, id, &mut progress, untaken)?;
    for approval_id in open_approvals {
        told.extend(progress.record_in(store, id, cancelled_approval(approval_id))?);
    }
    let exited =
        EventBody::AgentExited { reason: ExitReason::HubRestart, code: None, signal: None, stderr_tail: vec![] };
    progress.outlive_this_hub(store.sessions_following_by_task()?.contains(id));
    told.extend(progress.record_in(store, id, exited)?);
    Ok(told)
}

fn drop_untaken(store: &Store, id: &SessionId, untaken: Vec<Seq>) -> Result<Judged, StoreError> {
    let session = store.get_session(id)?.session;
    let mut progress = Progress::recorded(&session, &store.open_approvals(id)?, None, untaken.clone(), None);
    drop_untaken_in(store, id, &mut progress, untaken)
}

fn drop_untaken_in(
    store: &Store,
    id: &SessionId,
    progress: &mut Progress,
    untaken: Vec<Seq>,
) -> Result<Judged, StoreError> {
    let mut told = Judged::default();
    for prompt in untaken {
        told.extend(progress.record_in(store, id, EventBody::PromptDropped { prompt })?);
    }
    Ok(told)
}
