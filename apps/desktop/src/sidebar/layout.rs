use gpui_kit::{App, Context, Window};
use protocol::client::sidebar::{Edit, EditOutcome, SectionId, SidebarClient};
use protocol::model::ProjectId;

use super::Layout;
use crate::app::AppView;

impl AppView {
    pub(crate) fn sidebar_filter(&self, cx: &App) -> Option<ProjectId> {
        super::grouping::Order::new(self, self.sidebar_preferences(cx)).filter
    }

    pub(crate) fn expand_section(&mut self, id: SectionId, cx: &mut Context<Self>) {
        let sidebar = self.sidebar_preferences(cx);
        if sidebar.layout == Layout::Sections && sidebar.collapsed_sections.contains(&id) {
            self.toggle_section(id, cx);
        }
    }

    pub(super) fn toggle_section(&mut self, id: SectionId, cx: &mut Context<Self>) {
        self.sidebar.folding_sections.insert(id.clone());
        self.change_sidebar(cx, |sidebar| {
            if !sidebar.collapsed_sections.remove(&id) {
                sidebar.collapsed_sections.insert(id);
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
        let editing = self.hub().send(|api: SidebarClient| api.edit(edit));
        cx.spawn(async move |this, cx| {
            let result = client_core::refusals::worded(action, editing.await);
            let _ = this.update(cx, |app, cx| match result {
                Ok(EditOutcome::Created { id }) => {
                    app.sidebar.reveal = Some(id);
                    app.change_sidebar(cx, |sidebar| sidebar.layout = Layout::Sections);
                }
                Err(why) => app.show_error(why, cx),
                Ok(_) => {}
            });
        })
        .detach();
    }
}
