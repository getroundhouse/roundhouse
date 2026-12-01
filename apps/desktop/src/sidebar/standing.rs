use gpui_kit::App;
use look::{Signal, Work};
use protocol::model::Workspace;

use crate::app::AppView;

pub(crate) struct Standing {
    pub(crate) signal: Signal,
    pub(crate) work: Work,
    pub(crate) needs_a_look: bool,
}

pub(crate) fn standing(app: &AppView, workspace: &Workspace, cx: &App) -> Standing {
    let chats = app.records().sessions(&workspace.id);
    let needs_a_look = needs_a_look(app, workspace, cx);
    let signal = client_ui::workspace_signal(workspace, chats);
    let work = client_ui::recorded_work(&app.records().workspace_pull_request(&workspace.id));
    Standing { signal, work, needs_a_look }
}

pub(super) fn needs_a_look(app: &AppView, workspace: &Workspace, cx: &App) -> bool {
    let chats = app.records().sessions(&workspace.id);
    client_core::marking::needs_a_look(workspace, chats, app.shows_unread(&workspace.id, cx))
}

pub(crate) fn needing_a_look(app: &AppView, cx: &App) -> usize {
    app.records().workspaces().iter().filter(|w| super::lists(w) && needs_a_look(app, w, cx)).count()
}

#[cfg(any(test, feature = "testing"))]
impl AppView {
    pub fn work_shown(&self, id: &protocol::model::WorkspaceId, cx: &App) -> Option<Work> {
        let workspace = self.records().workspace(id)?;
        Some(standing(self, workspace, cx).work)
    }
}
