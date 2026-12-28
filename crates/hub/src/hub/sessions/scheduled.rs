use std::collections::{HashMap, HashSet};
use std::pin::pin;
use std::sync::{Arc, Weak};

use parking_lot::{Mutex, MutexGuard};
use protocol::model::{AgentDescription, SessionId, SetupStatus, WorkspaceId};
use tokio::sync::OnceCell;

use super::Sessions;
use crate::hub::Hub;
use crate::lifecycle::{self, WorkspaceHandle};
use crate::scheduling::{Running, SessionHandle, SessionView, SubmitError, blocking, prepare};
use crate::store::Store;

#[derive(Default)]
pub struct SessionOwners {
    sessions: Arc<Mutex<Sessions>>,
    hub: Weak<Hub>,
}

/// Only one read can start the task. A slow read holds up no other chat.
pub(super) type Schedules = HashMap<SessionId, Arc<OnceCell<Option<Running>>>>;

pub(super) type Workspaces = HashMap<WorkspaceId, Arc<OnceCell<Option<lifecycle::Running>>>>;

impl Hub {
    fn owners(self: &Arc<Self>) -> SessionOwners {
        SessionOwners { sessions: self.sessions.sessions.clone(), hub: Arc::downgrade(self) }
    }

    pub async fn workspace_lifecycle(self: &Arc<Self>, id: &WorkspaceId) -> Result<WorkspaceHandle, SubmitError> {
        self.owners().workspace(&self.store, id, || self.agents.iter().map(|a| a.description.clone()).collect()).await
    }

    pub async fn scheduled_session(self: &Arc<Self>, id: &SessionId) -> Result<SessionHandle, SubmitError> {
        self.owners()
            .open(&self.store, id, || self.agents.iter().map(|offer| offer.description.clone()).collect())
            .await
    }
}

impl SessionOwners {
    pub(in crate::hub) fn lock(&self) -> MutexGuard<'_, Sessions> {
        self.sessions.lock()
    }

    pub(crate) fn resident(&self, id: &SessionId) -> Option<SessionHandle> {
        let slot = {
            let sessions = self.lock();
            if sessions.finishing {
                return None;
            }
            sessions.scheduled.get(id)?.clone()
        };
        slot.get()?.as_ref()?.handle()
    }

    /// Waits for something else to open the chat.
    pub(in crate::hub) async fn once_resident(&self, id: &SessionId) -> SessionHandle {
        let opened = self.lock().opened.clone();
        loop {
            let mut next = pin!(opened.notified());
            next.as_mut().enable();
            if let Some(chat) = self.resident(id) {
                return chat;
            }
            next.await;
        }
    }

    /// Only a current subscription can confirm that a warm agent is still idle.
    pub(crate) fn fresh(&self) -> HashSet<SessionId> {
        let slots = self.lock().scheduled.clone();
        slots
            .into_iter()
            .filter_map(|(id, slot)| {
                let handle = slot.get()?.as_ref()?.handle()?;
                (!handle.view().borrow().stale).then_some(id)
            })
            .collect()
    }

    pub(in crate::hub) fn running_setups(&self) -> usize {
        self.setting_up().len()
    }

    pub(in crate::hub) fn setting_up(&self) -> Vec<WorkspaceId> {
        let slots = self.lock().workspaces.clone();
        slots
            .into_iter()
            .filter_map(|(id, slot)| {
                let running = slot.get()?.as_ref()?.handle.view().borrow().setup == SetupStatus::Running;
                running.then_some(id)
            })
            .collect()
    }

    pub(in crate::hub) fn count_chats(&self, counts: impl Fn(&SessionView) -> bool) -> usize {
        let slots: Vec<_> = self.lock().scheduled.values().cloned().collect();
        slots
            .iter()
            .filter_map(|slot| slot.get()?.as_ref()?.handle())
            .filter(|chat| counts(&chat.view().borrow()))
            .count()
    }

    pub async fn workspace(
        &self,
        store: &Arc<Store>,
        id: &WorkspaceId,
        agents: impl Fn() -> Arc<[AgentDescription]>,
    ) -> Result<WorkspaceHandle, SubmitError> {
        let slot = {
            let mut sessions = self.lock();
            if sessions.finishing {
                return Err(SubmitError::Closing);
            }
            sessions.workspaces.entry(id.clone()).or_default().clone()
        };
        let owner = slot
            .get_or_try_init(|| async {
                let chats =
                    WorkspaceChats { owners: Arc::downgrade(&self.sessions), hub: self.hub.clone(), agents: agents() };
                lifecycle::Running::start(store.clone(), id.clone(), chats).await.map(Some)
            })
            .await?;
        owner.as_ref().map(|running| running.handle.clone()).ok_or(SubmitError::Closing)
    }

    pub async fn open(
        &self,
        store: &Arc<Store>,
        id: &SessionId,
        agents: impl Fn() -> Arc<[AgentDescription]>,
    ) -> Result<SessionHandle, SubmitError> {
        self.open_with(store, id, &agents, || async {
            let (reader, chat) = (store.clone(), id.clone());
            let workspace = blocking(move || reader.get_session(&chat)).await?.session.workspace_id;
            Ok(self.workspace(store, &workspace, &agents).await?.observe())
        })
        .await
    }

    async fn open_with<F: Future<Output = Result<lifecycle::Observer, SubmitError>>>(
        &self,
        store: &Arc<Store>,
        id: &SessionId,
        agents: impl Fn() -> Arc<[AgentDescription]>,
        observe: impl Fn() -> F,
    ) -> Result<SessionHandle, SubmitError> {
        loop {
            let slot = {
                let mut sessions = self.lock();
                if sessions.finishing || sessions.deleted.contains(id) {
                    return Err(SubmitError::Closing);
                }
                sessions.scheduled.entry(id.clone()).or_default().clone()
            };
            let running = slot
                .get_or_try_init(|| async {
                    let view = observe().await?;
                    let start = prepare(store.clone(), id.clone(), agents(), view).await?;
                    let sessions = self.lock();
                    if sessions.finishing || sessions.deleted.contains(id) {
                        return Ok::<_, SubmitError>(None);
                    }
                    let registration = Registration {
                        sessions: Arc::downgrade(&self.sessions),
                        hub: self.hub.clone(),
                        id: id.clone(),
                    };
                    Ok(Some(start(registration)))
                })
                .await?;
            let Some(running) = running else { return Err(SubmitError::Closing) };
            if let Some(handle) = running.handle() {
                self.lock().opened.notify_waiters();
                return Ok(handle);
            }
            // The last caller has let go of a closed chat. Let it finish before reading a new copy.
            running.finished().await;
        }
    }

    /// The hub has let go of the workers. Finish every write, even if callers still hold handles, and tell clients of
    /// it.
    pub async fn finish(&self) {
        let (slots, workspaces, follow_ups) = {
            let mut sessions = self.lock();
            sessions.finishing = true;
            (
                sessions.scheduled.values().cloned().collect::<Vec<_>>(),
                sessions.workspaces.values().cloned().collect::<Vec<_>>(),
                sessions.follow_ups.clone(),
            )
        };
        for slot in workspaces {
            if let Some(workspace) = slot.get_or_init(|| async { None }).await {
                workspace.finish().await;
            }
        }
        for slot in &slots {
            if let Some(running) = slot.get_or_init(|| async { None }).await {
                running.finish();
            }
        }
        for slot in slots {
            if let Some(Some(running)) = slot.get() {
                running.finished().await;
            }
        }
        // Each chat's task has added its last.
        follow_ups.finished().await;
    }
}

#[derive(Clone)]
pub(crate) struct WorkspaceChats {
    owners: Weak<Mutex<Sessions>>,
    hub: Weak<Hub>,
    agents: Arc<[AgentDescription]>,
}

impl WorkspaceChats {
    fn owners(&self) -> Option<SessionOwners> {
        Some(SessionOwners { sessions: self.owners.upgrade()?, hub: self.hub.clone() })
    }

    pub(crate) fn fresh(&self) -> HashSet<SessionId> {
        self.owners().map_or_default(|owners| owners.fresh())
    }

    /// A chat can have pending work on disk even when nobody has opened it in this hub.
    pub(crate) async fn wake(
        &self,
        store: &Arc<Store>,
        workspace: &WorkspaceId,
        view: lifecycle::Observer,
    ) -> Result<(), SubmitError> {
        let owners = self.owners().ok_or(SubmitError::Closing)?;
        let (source, id) = (store.clone(), workspace.clone());
        let chats = blocking(move || source.list_sessions(&id)).await?;
        for chat in chats {
            owners.open_with(store, &chat.id, || self.agents.clone(), || std::future::ready(Ok(view.clone()))).await?;
        }
        Ok(())
    }
}

pub(crate) struct Registration {
    sessions: Weak<Mutex<Sessions>>,
    hub: Weak<Hub>,
    id: SessionId,
}

impl Registration {
    pub(crate) fn hub(&self) -> Option<Arc<Hub>> {
        self.hub.upgrade()
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        if let Some(sessions) = self.sessions.upgrade() {
            sessions.lock().scheduled.remove(&self.id);
        }
    }
}
