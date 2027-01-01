//! What a right-click offers on a project's heading in the sidebar.

use gpui_kit::assets::IconName;
use gpui_kit::{App, Window};
use look::{Menu, menu_row};
use protocol::link::Link;
use protocol::model::ProjectId;

use crate::link_menu::copy_link;
use crate::{Choose, choosing};

pub struct ProjectMenu {
    pub project: ProjectId,
    pub new_workspace: Choose,
    pub settings: Choose,
}

impl ProjectMenu {
    pub fn rows(&self, menu: Menu, _: &mut Window, _: &mut App) -> Menu {
        menu.row(choosing(menu_row("New workspace").icon(IconName::Plus), &self.new_workspace))
            .row(copy_link(&Link::Project(self.project.clone())))
            .separator()
            .row(choosing(menu_row("Project settings").icon(IconName::Settings), &self.settings))
    }
}
