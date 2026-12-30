use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::chat_lists::WorkspaceIndex;
use protocol::client::workspaces::{WorkspaceDetail, WorkspaceTerminals, WorkspacesClient};
use protocol::model::WorkspaceId;
use rrpc::Error;

use crate::client::follow::{Following, Reach};
use crate::client::{ListWatch, Lists};
use crate::records::{HubRecords, WorkspaceErrors};

#[derive(Clone, Hash, Eq, PartialEq)]
enum Pane {
    Detail(WorkspaceId),
    Terminals(WorkspaceId),
}

type Wanted = HashMap<Pane, usize>;

#[derive(Clone)]
pub(in crate::client) struct Workspaces {
    follow: Following<Wanted>,
}

impl Workspaces {
    pub(in crate::client) fn start(lists: Arc<Mutex<Lists>>, records: Reach<HubRecords>) -> Self {
        let follow = Following::unstarted(Wanted::new()).start_thread(None, move |_, shared, woken| {
            let client: WorkspacesClient = lists.lock().subscriptions.client();
            let index = ListWatch::new(client.list());
            let mut reads = Reads { index, panes: HashMap::new() };
            loop {
                let wanted = shared.held.lock();
                let connected = records.change(|held| reads.publish(held, &wanted, &client));
                drop(wanted);
                if !connected || !reads.wait(&woken) {
                    break;
                }
            }
        });
        Self { follow }
    }

    pub(in crate::client) fn follow(&self, id: &WorkspaceId) -> FollowedWorkspace {
        self.keep(Pane::Detail(id.clone()))
    }

    pub(in crate::client) fn terminals(&self, id: &WorkspaceId) -> FollowedTerminals {
        FollowedTerminals { _held: self.keep(Pane::Terminals(id.clone())) }
    }

    fn keep(&self, pane: Pane) -> FollowedWorkspace {
        self.follow.quietly(|wanted| *wanted.entry(pane.clone()).or_default() += 1);
        self.follow.wake();
        FollowedWorkspace { follow: self.follow.clone(), pane }
    }
}

/// Reuse each watch across same-device reconnects. The session replaces its value on the first new baseline.
struct Reads {
    index: ListWatch<WorkspaceIndex>,
    panes: HashMap<Pane, Read>,
}

enum Read {
    Detail(ListWatch<WorkspaceDetail>),
    Terminals(ListWatch<WorkspaceTerminals>),
}

impl Reads {
    fn publish(&mut self, held: &mut HubRecords, wanted: &Wanted, client: &WorkspacesClient) -> bool {
        // A same-scope reconnect retains the last publication. A changed authority drops it, even
        // if the new driver has already cleared the denial before this thread wakes.
        let mut errors = WorkspaceErrors {
            directory: self.index.fresh().err().filter(|e| *e != Error::Disconnected),
            ..WorkspaceErrors::default()
        };
        let mut changed = match self.index.current() {
            Ok(Some(list)) => held.apply_workspaces(list.value),
            Ok(None) | Err(_) => held.forget_directory(),
        };
        self.panes.retain(|pane, _| {
            if wanted.contains_key(pane) {
                return true;
            }
            changed |= match pane {
                Pane::Detail(id) => held.forget_detail(id),
                Pane::Terminals(id) => held.forget_terminals(id),
            };
            false
        });
        for pane in wanted.keys() {
            let read = self.panes.entry(pane.clone()).or_insert_with(|| match pane {
                Pane::Detail(id) => Read::Detail(ListWatch::new(client.detail(id.clone()))),
                Pane::Terminals(id) => Read::Terminals(ListWatch::new(client.terminals(id.clone()))),
            });
            changed |= match (pane, read) {
                (Pane::Detail(id), Read::Detail(watch)) => {
                    match update(watch, id, |detail| &detail.id, &mut errors.details) {
                        Update::Publish(detail) => held.apply_detail(detail),
                        Update::Expired => held.expire_detail(id),
                        Update::Forget => held.forget_detail(id),
                        Update::Keep => false,
                    }
                }
                (Pane::Terminals(id), Read::Terminals(watch)) => {
                    match update(watch, id, |list| &list.id, &mut errors.terminals) {
                        Update::Publish(list) => held.apply_terminals(list),
                        Update::Expired | Update::Forget => held.forget_terminals(id),
                        Update::Keep => false,
                    }
                }
                _ => unreachable!("each pane opens its corresponding read"),
            };
        }
        changed |= held.workspace_errors(errors);
        changed
    }

    fn wait(&self, woken: &flume::Receiver<()>) -> bool {
        let mut wait = flume::Selector::new().recv(woken, |result| result.is_ok()).recv(self.index.changed(), |_| true);
        for pane in self.panes.values() {
            let changed = match pane {
                Read::Detail(watch) => watch.changed(),
                Read::Terminals(watch) => watch.changed(),
            };
            wait = wait.recv(changed, |_| true);
        }
        wait.wait()
    }
}

enum Update<T> {
    Publish(Arc<T>),
    Expired,
    Forget,
    Keep,
}

fn update<T>(
    watch: &ListWatch<T>,
    id: &WorkspaceId,
    workspace: impl Fn(&T) -> &WorkspaceId,
    failures: &mut HashMap<WorkspaceId, Error>,
) -> Update<T> {
    match watch.fresh() {
        Ok(Some(value)) if workspace(&value) == id => return Update::Publish(value),
        Ok(Some(_)) => {
            failures.insert(id.clone(), Error::Malformed);
            return Update::Forget;
        }
        Err(Error::Expired) => return Update::Expired,
        Ok(None) | Err(Error::Disconnected) => {}
        Err(error) => {
            failures.insert(id.clone(), error);
        }
    }
    if matches!(watch.current(), Ok(Some(_))) { Update::Keep } else { Update::Forget }
}

pub struct FollowedTerminals {
    _held: FollowedWorkspace,
}

pub struct FollowedWorkspace {
    follow: Following<Wanted>,
    pane: Pane,
}

impl FollowedWorkspace {
    pub fn workspace(&self) -> &WorkspaceId {
        match &self.pane {
            Pane::Detail(id) | Pane::Terminals(id) => id,
        }
    }
}

impl Drop for FollowedWorkspace {
    fn drop(&mut self) {
        self.follow.quietly(|wanted| {
            if let Some(count) = wanted.get_mut(&self.pane) {
                *count -= 1;
                if *count == 0 {
                    wanted.remove(&self.pane);
                }
            }
        });
        self.follow.wake();
    }
}
