use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use protocol::model::{GithubRepositoryName, IssueNumber, ReferenceAsk, WorkspaceId};
use tokio::sync::watch;

use super::Followed;
use crate::github_cache::Item;
use crate::hub::Hub;

pub(crate) struct Followers {
    /// How many subscriptions follow each, since a [`Following`] adds and takes out each it follows only once.
    by: Mutex<HashMap<Followed, usize>>,
    changed: watch::Sender<()>,
}

impl Default for Followers {
    fn default() -> Self {
        Self { by: Mutex::default(), changed: watch::Sender::new(()) }
    }
}

impl Followers {
    fn add<'a>(&self, of: impl IntoIterator<Item = &'a Followed>) {
        let mut followers = self.by.lock();
        for followed in of {
            *followers.entry(followed.clone()).or_default() += 1;
        }
    }

    fn remove<'a>(&self, of: impl IntoIterator<Item = &'a Followed>) {
        let mut followers = self.by.lock();
        for followed in of {
            if let Some(count) = followers.get_mut(followed) {
                *count -= 1;
                if *count == 0 {
                    followers.remove(followed);
                }
            }
        }
    }

    pub(crate) fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    /// Each as it's asked for, so two that name one issue in different case are both here.
    pub(crate) fn reference_asks(&self) -> HashSet<ReferenceAsk> {
        let followers = self.by.lock();
        let ask = |followed: &Followed| match followed {
            Followed::Reference(ask) => Some(ask.clone()),
            Followed::Proposal(_)
            | Followed::Hub
            | Followed::Workspace(_)
            | Followed::Session(_)
            | Followed::Terminal(_) => None,
        };
        followers.keys().filter_map(ask).collect()
    }

    pub(crate) fn follows(&self, followed: &Followed) -> bool {
        self.by.lock().contains_key(followed)
    }

    pub(crate) fn workspaces(&self) -> HashSet<WorkspaceId> {
        let followers = self.by.lock();
        let workspace = |followed: &Followed| match followed {
            Followed::Workspace(id) => Some(id.clone()),
            Followed::Proposal(_)
            | Followed::Hub
            | Followed::Session(_)
            | Followed::Terminal(_)
            | Followed::Reference(_) => None,
        };
        followers.keys().filter_map(workspace).collect()
    }

    /// Each once, whatever the case of its repository's name, since GitHub's names ignore case.
    pub(crate) fn references(&self) -> Vec<(GithubRepositoryName, IssueNumber)> {
        let followers = self.by.lock();
        let (mut items, mut all) = (HashSet::new(), Vec::new());
        for followed in followers.keys() {
            match followed {
                Followed::Reference(ask) if items.insert(Item::new(&ask.repository, ask.number)) => {
                    all.push((ask.repository.clone(), ask.number));
                }
                Followed::Reference(_)
                | Followed::Proposal(_)
                | Followed::Hub
                | Followed::Workspace(_)
                | Followed::Session(_)
                | Followed::Terminal(_) => {}
            }
        }
        all
    }
}

/// Takes out its entries as it's dropped, when the subscription stops or its connection ends.
pub(crate) struct Following {
    hub: Weak<Hub>,
    of: HashSet<Followed>,
}

impl Following {
    pub(crate) fn replace(&mut self, of: impl IntoIterator<Item = Followed>) {
        let of: HashSet<Followed> = of.into_iter().collect();
        let Some(hub) = self.hub.upgrade() else { return };
        let newly: Vec<Followed> = of.difference(&self.of).cloned().collect();
        let gone: Vec<Followed> = self.of.difference(&of).cloned().collect();
        hub.followers.add(&newly);
        hub.followers.remove(&gone);
        self.of = of;
        hub.newly_followed(&newly);
        hub.no_longer_followed(&gone);
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        let Some(hub) = self.hub.upgrade() else { return };
        let of: Vec<Followed> = self.of.drain().collect();
        // Taken out first, so what's done next never counts it.
        hub.followers.remove(&of);
        hub.no_longer_followed(&of);
    }
}

impl Hub {
    /// The test hub observes session followers on both client protocols.
    #[cfg(feature = "testing")]
    pub fn session_followers(&self) -> Vec<(protocol::model::Level, usize)> {
        self.followers
            .by
            .lock()
            .iter()
            .filter_map(|(level, &count)| {
                let Followed::Session(id) = level else { return None };
                Some((protocol::model::Level::Session { id: id.clone() }, count))
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn followed(&self, followed: &Followed) -> bool {
        self.followers.follows(followed)
    }

    pub(crate) fn follow(self: &Arc<Self>, of: impl IntoIterator<Item = Followed>) -> Following {
        let mut following = Following { hub: Arc::downgrade(self), of: HashSet::new() };
        following.replace(of);
        following
    }

    /// Each step reads the list for what's followed now rather than going by `of`, so what's done last is what's so
    /// once followers stop coming and going.
    fn newly_followed(self: &Arc<Self>, of: &[Followed]) {
        if !of.is_empty() {
            self.followers.changed.send_replace(());
        }
        let (mut references, mut workspaces) = (Vec::new(), Vec::new());
        for followed in of {
            match followed {
                Followed::Terminal(id) => self.terminal_watching_soon(id),
                Followed::Workspace(id) => {
                    self.changes_watching_soon(id);
                    workspaces.push(id.clone());
                }
                Followed::Reference(ask) => references.push(ask.clone()),
                Followed::Proposal(_) | Followed::Hub | Followed::Session(_) => {}
            }
        }
        self.read_newly_followed(references, workspaces);
    }

    fn no_longer_followed(self: &Arc<Self>, of: &[Followed]) {
        if !of.is_empty() {
            self.followers.changed.send_replace(());
        }
        for followed in of {
            match followed {
                Followed::Terminal(id) => self.terminal_watching_soon(id),
                Followed::Workspace(id) => self.changes_watching_soon(id),
                Followed::Proposal(_) | Followed::Hub | Followed::Session(_) | Followed::Reference(_) => {}
            }
        }
    }
}
