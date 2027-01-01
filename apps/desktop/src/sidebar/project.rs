use std::rc::Rc;

use client_ui::ProjectMenu;
use client_ui::sidebar::{Folds, GroupHeading};
use gpui_kit::component::{Icon, IconName};
use gpui_kit::{
    AnyElement, Context, ElementId, IntoElement, StatefulInteractiveElement as _, TestSupportExt as _, Window,
};
use look::RightClickMenu as _;
use protocol::model::{ProjectId, WorkspaceId};

use super::drag::{self, Dragged};
use super::plus;
use crate::app::AppView;
use crate::settings::PageId;
use crate::sides::{Side, Sidebar};

/// A collapsed project's name stands out while one of its workspaces needs a look. It has no mark, since what its
/// agents are doing isn't about the person.
pub(super) fn row(
    app: &AppView,
    index: usize,
    fold: Folds,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let project = &app.records().projects()[index];
    let toggled = project.id.clone();
    let heading = GroupHeading {
        id: format!("project-{}", project.id).into(),
        name: project.name.clone().into(),
        icon: Some(Icon::new(IconName::Folder)),
        attention: app.sidebar.counts[index].attention,
        fold,
    };
    let new_in = project.id.clone();
    let id = ElementId::Name(format!("new-in-{}", project.id).into());
    let row = plus::heading(heading, id, window, cx, |button, cx| {
        let button = if app.is_connected() && app.current_project().as_ref() == Some(&project.id) {
            button.tooltip_with_action("New workspace", &crate::NewWorkspace, None)
        } else {
            button.tooltip("New workspace")
        };
        button
            .keeps_its_press()
            .on_click(cx.listener(move |t, _, window, cx| t.open_new_workspace(new_in.clone(), window, cx)))
    });
    let menu = menu(&project.id, cx);
    drag::heading(row, Dragged::Project(project.id.clone()), cx)
        .on_click(cx.listener(move |t, _, _, cx| t.toggle_project(&toggled, cx)))
        .test_support()
        .right_click_menu(move |opening, window, cx| menu.rows(opening, window, cx), window)
        .into_any_element()
}

fn menu(project: &ProjectId, cx: &Context<AppView>) -> ProjectMenu {
    let (to_make, to_set) = (cx.weak_entity(), cx.weak_entity());
    let (made_in, set) = (project.clone(), project.clone());
    ProjectMenu {
        project: project.clone(),
        new_workspace: Rc::new(move |window, cx| {
            let _ = to_make.update(cx, |t, cx| t.open_new_workspace(made_in.clone(), window, cx));
        }),
        settings: Rc::new(move |window, cx| {
            let page = PageId::ProjectGeneral(set.clone());
            let _ = to_set.update(cx, |t, cx| t.open_settings_at(Some(page), window, cx));
        }),
    }
}

impl AppView {
    pub(crate) fn toggle_project(&mut self, project: &ProjectId, cx: &mut Context<Self>) {
        self.sidebar.folding.insert(project.clone());
        self.change_sidebar(cx, |sidebar| {
            if !sidebar.collapsed_projects.remove(project) {
                sidebar.collapsed_projects.insert(project.clone());
            }
        });
    }

    pub(crate) fn show_in_sidebar(&mut self, workspace: &WorkspaceId, cx: &mut Context<Self>) {
        let Some(project) = self.workspace_to_show(workspace).map(|w| w.project_id.clone()) else { return };
        if let Some(filter) = self.sidebar_filter(cx) {
            if filter == project && self.sidebar_preferences(cx).layout == super::Layout::Project {
                return;
            }
            if filter != project {
                self.change_sidebar(cx, |s| s.filter = None);
            }
        }
        if self.sidebar.sections.pinned.contains(workspace) {
            return;
        }
        match self.sidebar_preferences(cx).layout {
            super::Layout::Project => self.expand_project(&project, cx),
            super::Layout::Sections => {
                let section = self.sidebar.sections.sections.iter().find(|s| s.workspaces.contains(workspace));
                if let Some(section) = section {
                    self.expand_section(section.id.clone(), cx);
                }
            }
            super::Layout::Status | super::Layout::Recent => {}
        }
    }

    pub(crate) fn expand_project(&mut self, project: &ProjectId, cx: &mut Context<Self>) {
        if self.sidebar_preferences(cx).collapsed_projects.contains(project) {
            self.toggle_project(project, cx);
        }
    }

    pub(crate) fn reveal_project(&mut self, project: &ProjectId, cx: &mut Context<Self>) {
        let top = if let Some((_, group)) =
            self.sidebar.groups.iter().find(|(id, _)| matches!(id, Dragged::Project(p) if p == project))
        {
            let start = group.start;
            self.expand_project(project, cx);
            start
        } else {
            self.change_sidebar(cx, |s| s.filter = Some(project.clone()));
            gpui_kit::Pixels::ZERO
        };
        self.sidebar_scroll.set_offset(gpui_kit::point(self.sidebar_scroll.offset().x, -top));
        if Side::Left.state(cx) == Sidebar::Hidden {
            Side::Left.toggle(cx);
        }
        cx.notify();
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn dragging_a_project(&self) -> bool {
        self.sidebar.dragging.is_some()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn projects_folding(&self) -> usize {
        self.sidebar.folding.len()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn saved_project_order<'a>(&self, cx: &'a gpui_kit::App) -> &'a [ProjectId] {
        &self.sidebar_preferences(cx).project_order
    }
}
