use std::sync::Arc;

use protocol::model::WorkspaceId;

use super::failing::Keeping;
use super::keepers::Keeper;
use super::kept::Change;
use super::kinds::Kind;
use crate::hub::Hub;
use crate::worker_link::WorkerLink;

/// The one way the hub keeps what a workspace's worker says. Each change asks again, under the lock every change
/// takes, whether it's still the workspace's worker, so one replaced meanwhile changes nothing.
pub(crate) struct WorkerWord<'a> {
    hub: &'a Hub,
    workspace_id: &'a WorkspaceId,
    link: &'a Arc<WorkerLink>,
}

impl Hub {
    /// `None` unless `link` is `workspace_id`'s worker now.
    pub(crate) fn worker_word<'a>(
        &'a self,
        workspace_id: &'a WorkspaceId,
        link: &'a Arc<WorkerLink>,
    ) -> Option<WorkerWord<'a>> {
        let word = WorkerWord { hub: self, workspace_id, link };
        word.still_its().then_some(word)
    }
}

impl WorkerWord<'_> {
    pub(crate) fn link(&self) -> &Arc<WorkerLink> {
        self.link
    }

    pub(crate) async fn read<K: Kind>(&self, of: K::Of, value: K::Value, read_at_ms: i64) -> Keeping {
        self.hub.observation_read_while::<K>(of, value, read_at_ms, || self.still_its()).await
    }

    pub(crate) async fn unreadable<K: Kind>(&self, of: K::Of) -> Keeping {
        self.hub.change_observation_while::<K>(of, || self.still_its(), |_| Change::Unreadable).await
    }

    pub(crate) async fn keeps<K: Kind>(&self, of: K::Of) -> Keeping {
        let keeper = self.keeper();
        let change = |_: &_| Change::KeptBy { keeper, at_ms: self.hub.now_ms() };
        self.hub.change_observation_while::<K>(of, || self.still_its(), change).await
    }

    pub(crate) async fn said<K: Kind>(&self, of: K::Of, value: K::Value, read_at_ms: i64) -> Keeping {
        let keeper = self.keeper();
        self.hub.observation_said_by_while::<K>(of, keeper, value, read_at_ms, || self.still_its()).await
    }

    fn keeper(&self) -> Keeper {
        Keeper::Worker(self.link.id)
    }

    fn still_its(&self) -> bool {
        self.link.is_current(&self.hub.workers.lock(), self.workspace_id)
    }
}
