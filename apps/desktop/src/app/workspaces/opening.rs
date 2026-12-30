use std::collections::HashMap;
use std::sync::Arc;

use client_core::FollowedWorkspace;
use client_core::records::{InWorkspace, Snapshot};
use gpui_kit::Context;
use protocol::client::chat_lists::WorkspaceRow;
use protocol::model::{WorkspaceId, WorkspaceStatus};

use super::in_view::InView;
use crate::app::AppView;

/// A command can finish before the directory reflects it. Only creation returns enough to open a pane immediately.
#[derive(Default)]
pub(in crate::app) struct Opening {
    created: HashMap<WorkspaceId, Created>,
    restoring: Option<(WorkspaceId, InView)>,
}

struct Created {
    row: Arc<WorkspaceRow>,
    /// If it disappears before the directory ever lists it, expiry ends the handoff even after leaving the pane.
    _until_listed: FollowedWorkspace,
}

impl Opening {
    pub(in crate::app) fn follow(&mut self, records: &Snapshot) {
        self.created.retain(|id, _| waiting(records, id));
    }

    pub(in crate::app) fn pane(&self, records: &Snapshot, id: &WorkspaceId) -> Option<InWorkspace> {
        self.created
            .get(id)
            .map(|made| records.showing_workspace(made.row.clone()))
            .or_else(|| records.in_workspace(id))
    }

    pub(super) fn restore(&mut self, id: WorkspaceId, from: InView) {
        self.restoring = Some((id, from));
    }
}

fn waiting(records: &Snapshot, id: &WorkspaceId) -> bool {
    !records.workspace_missing(id) && records.workspace(id).is_none_or(|row| row.status == WorkspaceStatus::Creating)
}

impl AppView {
    pub(in crate::app) fn received_workspace(&mut self, row: WorkspaceRow, cx: &mut Context<Self>) -> WorkspaceId {
        self.read_records(cx);
        let id = row.id.clone();
        if waiting(&self.records, &id)
            && let Some(feed) = self.feed()
        {
            let made = Created { row: Arc::new(row), _until_listed: feed.follow_workspace(&id) };
            self.opening.created.insert(id.clone(), made);
        }
        id
    }

    pub(crate) fn workspace_to_show(&self, id: &WorkspaceId) -> Option<&WorkspaceRow> {
        self.opening.created.get(id).map(|made| made.row.as_ref()).or_else(|| self.records.workspace(id))
    }

    pub(in crate::app) fn restored(&mut self) -> Option<WorkspaceId> {
        let (id, from) = self.opening.restoring.as_ref()?;
        let status = self.records.workspace(id).map(|row| row.status);
        if matches!(status, Some(WorkspaceStatus::Archived | WorkspaceStatus::Restoring)) {
            return None;
        }
        let choose = status == Some(WorkspaceStatus::Ready) && from.still(&self.in_view(), id);
        self.opening.restoring.take().filter(|_| choose).map(|(id, _)| id)
    }

    pub(in crate::app) fn drop_hidden_panes(&mut self, records: &Snapshot) {
        let shows = |id: &WorkspaceId| {
            self.opening.created.contains_key(id)
                || records.workspace(id).is_some_and(|w| w.status != WorkspaceStatus::Archived)
        };
        self.panes.retain(|id, _| {
            if shows(id) {
                return true;
            }
            self.notices.clear_comment(id);
            false
        });
        self.retitling.retain(|id, _| shows(id));
    }
}
