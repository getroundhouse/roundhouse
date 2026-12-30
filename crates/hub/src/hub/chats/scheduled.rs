use std::collections::{HashMap, HashSet};
use std::pin::pin;
use std::sync::{Arc, Weak};

use hub_scheduling::{Agents, InMemory, Stream, Work};
use parking_lot::{Mutex, MutexGuard};
use protocol::model::{AgentDescription, ChatId, SetupStatus, WorkspaceId};
use tokio::sync::OnceCell;

use super::Registry;
use crate::chat::Transcript;
use crate::hub::Hub;
use crate::lifecycle::{self, WorkspaceHandle};
use crate::scheduling::{Running, SchedulerHandle, SubmitError, blocking, prepare};
use crate::store::Store;

#[derive(Default)]
pub struct Schedulers {
    registry: Arc<Mutex<Registry>>,
    hub: Weak<Hub>,
}

/// Concurrent admissions share one task per chat.
pub(super) type Schedules = HashMap<ChatId, Arc<OnceCell<Option<Running>>>>;

pub(super) type Workspaces = HashMap<WorkspaceId, Arc<OnceCell<Option<lifecycle::Running>>>>;

impl Hub {
    fn owners(self: &Arc<Self>) -> Schedulers {
        Schedulers { registry: self.schedulers.registry.clone(), hub: Arc::downgrade(self) }
    }

    /// A passive read. A chat with no owner has no outstanding local commands.
    pub(crate) fn scheduling_facts(&self, id: &ChatId) -> (InMemory, Agents, Stream) {
        self.schedulers.scheduling_facts(id).unwrap_or_else(|| {
            let agents = Agents::new(self.agents.iter().map(|offer| offer.description.clone()).collect());
            (InMemory::default(), agents, Stream::Disconnected)
        })
    }

    // Reads must not start a task, even one that hasn't finished opening yet.
    #[cfg(test)]
    pub(crate) fn has_scheduler(&self, id: &ChatId) -> bool {
        self.schedulers.lock().scheduled.contains_key(id)
    }

    #[cfg(test)]
    pub(crate) fn has_workspace_lifecycle(&self, id: &WorkspaceId) -> bool {
        self.schedulers.lock().workspaces.contains_key(id)
    }

    pub async fn workspace_lifecycle(self: &Arc<Self>, id: &WorkspaceId) -> Result<WorkspaceHandle, SubmitError> {
        self.owners().workspace(&self.store, id, || self.agents.iter().map(|a| a.description.clone()).collect()).await
    }

    pub async fn scheduler(self: &Arc<Self>, id: &ChatId) -> Result<SchedulerHandle, SubmitError> {
        self.owners()
            .open(&self.store, id, || self.agents.iter().map(|offer| offer.description.clone()).collect())
            .await
    }
}

impl Schedulers {
    pub(in crate::hub) fn lock(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock()
    }

    /// Subscribing never allocates a scheduler or asks for a worker. Readers can outlive either.
    pub(crate) async fn transcript(&self, store: &Arc<Store>, id: &ChatId) -> Result<Arc<Transcript>, SubmitError> {
        if let Some(live) = self.lock().transcripts.get(id).and_then(Weak::upgrade) {
            return Ok(live);
        }
        let (reader, chat) = (store.clone(), id.clone());
        let (through, tail) = blocking(move || reader.unfinished(&chat)).await?;
        let mut registry = self.lock();
        registry.check_chat(store, id)?;
        let transcripts = &mut registry.transcripts;
        if transcripts.len() == transcripts.capacity() && !transcripts.contains_key(id) {
            transcripts.retain(|_, transcript| transcript.strong_count() != 0);
        }
        let slot = transcripts.entry(id.clone()).or_default();
        if let Some(live) = slot.upgrade() {
            return Ok(live);
        }
        let live = Arc::new(Transcript::new(through, tail));
        *slot = Arc::downgrade(&live);
        Ok(live)
    }

    pub(crate) fn scheduling_facts(&self, id: &ChatId) -> Option<(InMemory, Agents, Stream)> {
        let slot = self.lock().scheduled.get(id)?.clone();
        Some(slot.get()?.as_ref()?.scheduling_facts())
    }

    pub(crate) fn observe_work(&self, id: &ChatId) -> Option<tokio::sync::watch::Receiver<hub_scheduling::Work>> {
        let slot = self.lock().scheduled.get(id)?.clone();
        Some(slot.get()?.as_ref()?.work.clone())
    }

    pub(crate) fn fresh(&self) -> HashSet<ChatId> {
        self.lock().work().filter(|(_, work)| work.fresh).map(|(id, _)| id.clone()).collect()
    }

    pub(crate) fn keeps_awake(&self) -> bool {
        self.lock().work().any(|(_, work)| work.keeps_awake)
    }

    pub(crate) fn running_chats(&self) -> usize {
        self.lock().work().filter(|(_, work)| work.running).count()
    }

    pub(crate) fn resident(&self, id: &ChatId) -> Option<SchedulerHandle> {
        let slot = {
            let registry = self.lock();
            if registry.finishing {
                return None;
            }
            registry.scheduled.get(id)?.clone()
        };
        slot.get()?.as_ref()?.handle()
    }

    /// Waits for something else to open the chat.
    pub(in crate::hub) async fn once_resident(&self, id: &ChatId) -> SchedulerHandle {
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

    pub(in crate::hub) fn running_setups(&self) -> usize {
        self.lock().setting_up().count()
    }

    pub(in crate::hub) fn setting_up(&self) -> Vec<WorkspaceId> {
        self.lock().setting_up().cloned().collect()
    }

    pub async fn workspace(
        &self,
        store: &Arc<Store>,
        id: &WorkspaceId,
        agents: impl Fn() -> Arc<[AgentDescription]>,
    ) -> Result<WorkspaceHandle, SubmitError> {
        let slot = {
            let mut registry = self.lock();
            if registry.finishing {
                return Err(SubmitError::Closing);
            }
            registry.workspaces.entry(id.clone()).or_default().clone()
        };
        let owner = slot
            .get_or_try_init(|| async {
                let chats =
                    WorkspaceChats { owners: Arc::downgrade(&self.registry), hub: self.hub.clone(), agents: agents() };
                lifecycle::Running::start(store.clone(), id.clone(), chats).await.map(Some)
            })
            .await?;
        owner.as_ref().map(|running| running.handle.clone()).ok_or(SubmitError::Closing)
    }

    pub async fn open(
        &self,
        store: &Arc<Store>,
        id: &ChatId,
        agents: impl Fn() -> Arc<[AgentDescription]>,
    ) -> Result<SchedulerHandle, SubmitError> {
        self.open_with(store, id, &agents, || async {
            let (reader, chat) = (store.clone(), id.clone());
            let workspace = blocking(move || reader.chat_workspace(&chat)).await?;
            let view = self.workspace(store, &workspace, &agents).await?.observe();
            Ok((workspace, view))
        })
        .await
    }

    async fn open_with<F: Future<Output = Result<(WorkspaceId, lifecycle::Observer), SubmitError>>>(
        &self,
        store: &Arc<Store>,
        id: &ChatId,
        agents: impl Fn() -> Arc<[AgentDescription]>,
        observe: impl Fn() -> F,
    ) -> Result<SchedulerHandle, SubmitError> {
        loop {
            let slot = {
                let mut registry = self.lock();
                registry.check_chat(store, id)?;
                registry.scheduled.entry(id.clone()).or_default().clone()
            };
            let mut first = None;
            let running = slot
                .get_or_try_init(|| async {
                    let (workspace, view) = observe().await?;
                    let transcript = self.transcript(store, id).await?;
                    let chat = crate::hub::ChatKey { workspace_id: workspace, chat_id: id.clone() };
                    let start = prepare(store.clone(), chat, transcript, agents(), view).await?;
                    let registry = self.lock();
                    registry.check_chat(store, id)?;
                    let registration = Registration {
                        registry: Arc::downgrade(&self.registry),
                        hub: self.hub.clone(),
                        id: id.clone(),
                    };
                    let (running, handle) = start(registration);
                    first = Some(handle);
                    Ok::<_, SubmitError>(Some(running))
                })
                .await?;
            let Some(running) = running else { return Err(SubmitError::Closing) };
            if let Some(handle) = first.or_else(|| running.handle()) {
                self.lock().opened.notify_waiters();
                return Ok(handle);
            }
            // Admission closed before we got a handle. Wait for the last write before opening a new copy.
            running.finished().await;
        }
    }

    /// The hub has let go of the workers. Finish every write, even if callers still hold handles, and tell clients of
    /// it.
    pub async fn finish(&self) {
        let (slots, workspaces, follow_ups) = {
            let mut registry = self.lock();
            registry.finishing = true;
            (
                registry.scheduled.values().cloned().collect::<Vec<_>>(),
                registry.workspaces.values().cloned().collect::<Vec<_>>(),
                registry.follow_ups.clone(),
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
    owners: Weak<Mutex<Registry>>,
    hub: Weak<Hub>,
    agents: Arc<[AgentDescription]>,
}

impl WorkspaceChats {
    /// Use this workspace's observer directly, including during startup after a crash.
    pub(crate) async fn wake(
        &self,
        store: &Arc<Store>,
        workspace: &WorkspaceId,
        view: lifecycle::Observer,
    ) -> Result<(), SubmitError> {
        let registry = self.owners.upgrade().ok_or(SubmitError::Closing)?;
        let owners = Schedulers { registry, hub: self.hub.clone() };
        let (reader, id) = (store.clone(), workspace.clone());
        let chats = blocking(move || reader.chats_to_stop(&id)).await?;
        for chat in chats {
            owners
                .open_with(
                    store,
                    &chat,
                    || self.agents.clone(),
                    || std::future::ready(Ok((workspace.clone(), view.clone()))),
                )
                .await?;
        }
        Ok(())
    }

    pub(crate) fn fresh(&self) -> HashSet<ChatId> {
        self.owners.upgrade().map_or_default(|registry| Schedulers { registry, hub: self.hub.clone() }.fresh())
    }
}

impl Registry {
    fn check_chat(&self, store: &Store, id: &ChatId) -> Result<(), SubmitError> {
        if self.finishing {
            return Err(SubmitError::Closing);
        }
        if store.chat_was_deleted(id) {
            return Err(crate::store::StoreError::NotFound { kind: "chat", id: id.to_string() }.into());
        }
        Ok(())
    }

    fn work(&self) -> impl Iterator<Item = (&ChatId, Work)> {
        self.scheduled.iter().filter_map(|(id, slot)| Some((id, *slot.get()?.as_ref()?.work.borrow())))
    }

    fn setting_up(&self) -> impl Iterator<Item = &WorkspaceId> {
        self.workspaces.iter().filter_map(|(id, slot)| {
            let running = slot.get()?.as_ref()?.handle.view().borrow().setup == SetupStatus::Running;
            running.then_some(id)
        })
    }
}

pub(crate) struct Registration {
    registry: Weak<Mutex<Registry>>,
    hub: Weak<Hub>,
    id: ChatId,
}

impl Registration {
    pub(crate) fn hub(&self) -> Option<Arc<Hub>> {
        self.hub.upgrade()
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        if let Some(registry) = self.registry.upgrade() {
            registry.lock().scheduled.remove(&self.id);
        }
        if let Some(hub) = self.hub() {
            hub.store.chat_changed(&self.id);
        }
    }
}
