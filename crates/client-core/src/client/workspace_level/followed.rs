use std::collections::BTreeMap;

use protocol::client::listed::Listed;
use protocol::client::subscriptions::Subject;
use protocol::model::{Level, WorkspaceId};

use crate::client::Connection;
use crate::client::at_level::{AtLevel, LevelSource};
use crate::client::follow::{Following, Reach};
use crate::records::HubRecords;

/// How many handles are kept on each workspace.
#[derive(Default)]
pub(in crate::client) struct Wanted(BTreeMap<WorkspaceId, usize>);

impl AtLevel for WorkspaceId {
    type Wanted = Wanted;

    const LISTED_BEFORE_ANSWER: bool = true;

    fn wanted(wanted: &Wanted) -> Vec<Self> {
        wanted.0.keys().cloned().collect()
    }

    fn subject(self) -> Subject {
        Subject::Workspace { id: self }
    }

    fn level(self) -> Level {
        Level::Workspace { id: self }
    }

    fn at(level: Level) -> Option<Self> {
        match level {
            Level::Workspace { id } => Some(id),
            Level::Hub
            | Level::Session { .. }
            | Level::Terminal { .. }
            | Level::Reference { .. }
            | Level::Proposal { .. }
            | Level::Unknown => None,
        }
    }

    fn take_list(records: &mut HubRecords, listed: Listed) -> bool {
        match listed {
            Listed::Workspace(observations) => records.apply_workspace_list(observations),
            Listed::Hub(_) | Listed::Session(_) | Listed::Reference(_) | Listed::Proposal(_) | Listed::Unknown => false,
        }
    }
}

impl Wanted {
    pub(super) fn want(&mut self, id: WorkspaceId) {
        *self.0.entry(id).or_default() += 1;
    }

    pub(super) fn unwant(&mut self, id: &WorkspaceId) {
        if let Some(wanted) = self.0.get_mut(id) {
            *wanted -= 1;
            if *wanted == 0 {
                self.0.remove(id);
            }
        }
    }
}

#[derive(Clone)]
pub(in crate::client) struct Workspaces {
    follow: Following<Wanted>,
}

impl Workspaces {
    pub(in crate::client) fn start(connection: Option<&Connection>, records: Reach<HubRecords>) -> Self {
        let follow = Following::start(connection, Wanted::default(), move || LevelSource::<WorkspaceId>::new(records));
        Workspaces { follow }
    }

    pub(in crate::client) fn follow(&self, id: &WorkspaceId) -> FollowedWorkspace {
        self.follow.quietly(|wanted| wanted.want(id.clone()));
        self.follow.wake();
        FollowedWorkspace { follow: self.follow.clone(), id: id.clone() }
    }

    pub(in crate::client) fn reconnect(&self, connection: &Connection) {
        self.follow.reconnect(connection);
    }
}

/// While it's followed, the hub sends what only the workspace's own pane draws, such as its changed files and its pull
/// request's checks, and its worker watches its files. Once nothing follows it, the copy of the hub's records holds
/// none of that.
pub struct FollowedWorkspace {
    follow: Following<Wanted>,
    id: WorkspaceId,
}

impl FollowedWorkspace {
    pub fn workspace(&self) -> &WorkspaceId {
        &self.id
    }
}

impl Drop for FollowedWorkspace {
    fn drop(&mut self) {
        self.follow.quietly(|wanted| wanted.unwant(&self.id));
        self.follow.wake();
    }
}
