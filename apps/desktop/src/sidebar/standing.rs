use gpui_kit::App;
use look::{Signal, Work};
use protocol::client::chat_lists::WorkspaceRow;

use crate::app::AppView;

pub(crate) struct Standing {
    pub(crate) signal: Signal,
    pub(crate) work: Work,
    pub(crate) needs_a_look: bool,
}

pub(crate) fn standing(app: &AppView, workspace: &WorkspaceRow, cx: &App) -> Standing {
    let needs_a_look = app.row_alerts(workspace, cx).needs_a_look();
    let signal = client_ui::workspace_signal(workspace);
    let work = client_ui::recorded_work(workspace);
    Standing { signal, work, needs_a_look }
}

pub(crate) fn needing_a_look(app: &AppView, cx: &App) -> usize {
    app.records()
        .workspaces()
        .iter()
        .filter(|row| app.row_alerts(row, cx).needs_a_look())
        .filter(|row| super::lists(row))
        .count()
}

#[cfg(any(test, feature = "testing"))]
impl AppView {
    pub fn work_shown(&self, id: &protocol::model::WorkspaceId, cx: &App) -> Option<Work> {
        let workspace = self.records().workspace(id)?;
        Some(standing(self, workspace, cx).work)
    }
}
