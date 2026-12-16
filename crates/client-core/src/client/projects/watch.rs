use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Instant;

use parking_lot::{Condvar, Mutex};
use protocol::client::projects::{Change, Edit, ProjectList, Summary};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::Rev;
use rrpc::{Error, Result, Update};

use super::Scheduled;
use crate::Connection;
use crate::client::Carried;

/// A complete view. During a new hello, no replies from the old connection can advance it.
pub struct ProjectWatch {
    shared: Arc<Shared>,
    changed: flume::Receiver<()>,
}

struct Shared {
    state: Mutex<State>,
    ready: Condvar,
    signal: flume::Sender<()>,
}

struct State {
    generation: u64,
    list: Result<Option<Arc<ProjectList>>>,
    task: Option<Scheduled>,
}

struct Carry(Weak<Shared>);

impl Carried for Carry {
    fn carry_on(&self, connection: &Connection) -> bool {
        let Some(shared) = self.0.upgrade() else { return false };
        shared.reconnect(connection);
        true
    }

    fn gone(&self) -> bool {
        self.0.strong_count() == 0
    }
}

impl Connection {
    pub fn watch_projects(&self) -> ProjectWatch {
        ProjectWatch::start(Some(self))
    }
}

impl ProjectWatch {
    pub(crate) fn start(connection: Option<&Connection>) -> Self {
        let (signal, changed) = flume::bounded(1);
        let shared = Arc::new(Shared {
            state: Mutex::new(State { generation: 0, list: Ok(None), task: None }),
            ready: Condvar::new(),
            signal,
        });
        if let Some(connection) = connection {
            shared.reconnect(connection);
        }
        Self { shared, changed }
    }

    pub(crate) fn carried(&self) -> Box<dyn Carried> {
        Box::new(Carry(Arc::downgrade(&self.shared)))
    }

    pub fn current(&self) -> Result<Option<Arc<ProjectList>>> {
        self.shared.state.lock().list.clone()
    }

    pub fn changed(&self) -> &flume::Receiver<()> {
        &self.changed
    }

    /// Wait for local application only. A timeout here leaves the committed rename intact.
    pub fn wait_through(&self, revision: Rev, deadline: Instant) -> Result<Arc<ProjectList>> {
        let mut state = self.shared.state.lock();
        loop {
            if let Some(list) = state.list.as_ref().map_err(|e| *e)?
                && list.through >= revision
            {
                return Ok(list.clone());
            }
            if Instant::now() >= deadline {
                return Err(Error::Timeout);
            }
            self.shared.ready.wait_until(&mut state, deadline);
        }
    }
}

impl Shared {
    fn reconnect(self: &Arc<Self>, connection: &Connection) {
        let mut state = self.state.lock();
        state.task = None;
        state.generation += 1;
        state.list = Ok(None);
        let generation = state.generation;
        drop(state);
        self.notify();
        let task = connection.project_link().and_then(|link| {
            let read = link.client(Instant::now() + INITIAL_READ).summaries();
            let weak = Arc::downgrade(self);
            link.schedule(Box::pin(async move {
                if let Err(error) = follow(&weak, generation, read).await
                    && let Some(shared) = weak.upgrade()
                {
                    shared.publish(generation, Err(error));
                }
            }))
        });
        let mut state = self.state.lock();
        if state.generation == generation {
            match task {
                Ok(running) => state.task = Some(running),
                Err(error) => {
                    state.list = Err(error);
                    self.notify();
                }
            }
        }
    }

    fn publish(&self, generation: u64, list: Result<Arc<ProjectList>>) -> bool {
        let mut state = self.state.lock();
        if generation != state.generation {
            return false;
        }
        state.list = list.map(Some);
        self.notify();
        true
    }

    fn notify(&self) {
        self.ready.notify_all();
        let _ = self.signal.try_send(());
    }
}

async fn follow(shared: &Weak<Shared>, generation: u64, read: rrpc::Read<ProjectList, Change>) -> Result<()> {
    let mut watch = read.watch().await?;
    let mut list =
        Arc::new(std::mem::replace(&mut watch.initial, ProjectList { through: Rev::new(0), projects: vec![] }));
    loop {
        if list.through.get() != watch.through() {
            return Err(Error::Malformed);
        }
        if !shared.upgrade().is_some_and(|shared| shared.publish(generation, Ok(list.clone()))) {
            return Ok(());
        }
        let update = watch.next().await?;
        apply(Arc::make_mut(&mut list), update, Rev::new(watch.through()))?;
    }
}

pub(super) fn apply(list: &mut ProjectList, update: Update<ProjectList, Change>, through: Rev) -> Result<()> {
    if through < list.through {
        return Err(Error::Lagged);
    }
    match update {
        Update::Replace(replacement) => {
            if replacement.through != through {
                return Err(Error::Malformed);
            }
            *list = replacement;
        }
        Update::Value(change) => {
            if change.through != through {
                return Err(Error::Malformed);
            }
            if through == list.through {
                return Ok(());
            }
            let mut rows: HashMap<_, _> = list.projects.drain(..).map(|row| (row.id.clone(), row)).collect();
            for edit in std::iter::once(change.first).chain(change.rest) {
                match edit {
                    Edit::Replace(row) => {
                        if row.revision > through {
                            return Err(Error::Malformed);
                        }
                        if row.revision > list.through {
                            rows.insert(row.id.clone(), row);
                        }
                    }
                    Edit::Removed(id) => {
                        rows.remove(&id);
                    }
                }
            }
            list.projects.extend(rows.into_values());
            list.projects.sort_by(Summary::by_name);
            list.through = through;
        }
        Update::Progress => list.through = through,
    }
    Ok(())
}
