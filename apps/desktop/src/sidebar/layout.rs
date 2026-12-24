use gpui_kit::{App, Context, Window};
use protocol::client::sidebar::{Edit, EditOutcome, SectionId, SidebarClient};
use protocol::model::ProjectId;
use serde::{Deserialize, Serialize};

use crate::app::AppView;
use crate::settings;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Layout {
    Status,
    Sections,
    Recent,
    #[default]
    #[serde(other)]
    Project,
}

impl Layout {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Project => "Project",
            Self::Status => "Status",
            Self::Sections => "My sections",
            Self::Recent => "Activity date",
        }
    }
}

impl AppView {
    pub(crate) fn sidebar_filter(&self, cx: &App) -> Option<ProjectId> {
        super::grouping::Order::new(self, &settings::get(cx)).filter
    }

    pub(crate) fn expand_section(&mut self, id: SectionId, cx: &mut Context<Self>) {
        let settings = settings::get(cx);
        if settings.sidebar_layout == Layout::Sections && settings.collapsed_sections.contains(&id) {
            self.toggle_section(id, cx);
        }
    }

    pub(super) fn toggle_section(&mut self, id: SectionId, cx: &mut Context<Self>) {
        self.sidebar.folding_sections.insert(id.clone());
        settings::change(cx, |settings| {
            if !settings.collapsed_sections.remove(&id) {
                settings.collapsed_sections.insert(id);
            }
        });
    }

    pub(super) fn new_in_section(&mut self, id: SectionId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(project) = self.sidebar_filter(cx).or_else(|| self.current_project()) {
            self.open_new_workspace_in(project, Some(id), window, cx);
        }
    }

    pub(super) fn edit_sidebar(&self, edit: Edit, cx: &mut Context<Self>) {
        let action = match &edit {
            Edit::Create { .. } => "create the section",
            Edit::Rename { .. } => "edit the section",
            Edit::Move { .. } => "move the workspace",
            Edit::Remove { .. } => "remove the section",
            Edit::Reorder { .. } => "move the section",
            Edit::Pin { pinned: true, .. } => "pin the workspace",
            Edit::Pin { pinned: false, .. } => "unpin the workspace",
        };
        // Moving a workspace keeps its pin on the hub. Only unpin after the destination accepts the drop.
        let unpin = match &edit {
            Edit::Move { workspace, .. } if self.sidebar.sections.pinned.contains(workspace) => {
                Some(Edit::Pin { workspace: workspace.clone(), pinned: false })
            }
            _ => None,
        };
        let hub = self.hub().clone();
        let editing = hub.send(|api: SidebarClient| api.edit(edit));
        cx.spawn(async move |this, cx| {
            let mut result = client_core::refusals::worded(action, editing.await);
            if matches!(result, Ok(EditOutcome::Applied))
                && let Some(unpin) = unpin
            {
                let unpinning = hub.send(|api: SidebarClient| api.edit(unpin));
                result = client_core::refusals::worded("unpin the workspace", unpinning.await);
            }
            let _ = this.update(cx, |app, cx| match result {
                Ok(EditOutcome::Created { id }) => {
                    app.sidebar.reveal = Some(id);
                    settings::change(cx, |settings| settings.sidebar_layout = Layout::Sections);
                    cx.notify();
                }
                Err(why) => app.show_error(why, cx),
                Ok(_) => {}
            });
        })
        .detach();
    }
}
