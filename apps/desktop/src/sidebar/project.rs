use client_ui::sidebar::{Folds, GroupHeading};
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, ElementId, IntoElement, StatefulInteractiveElement as _, TestSupportExt as _, Window,
};
use protocol::model::{ProjectId, WorkspaceId};

use super::drag::{self, Dragged};
use super::plus;
use crate::app::AppView;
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
    let counts = app.sidebar.counts[index];
    let heading = GroupHeading {
        id: format!("project-{}", project.id).into(),
        name: project.name.clone().into(),
        icon: Some(Icon::new(IconName::Folder)),
        attention: counts.attention,
        fold: counts.has_workspaces.then_some(fold),
    };
    let new_in = project.id.clone();
    let creating = app.creating_in(cx) == Some(&project.id);
    let id = ElementId::Name(format!("new-in-{}", project.id).into());
    let row = plus::heading(heading, id, window, cx, |button, cx| {
        let button = if app.is_connected() && app.current_project().as_ref() == Some(&project.id) {
            button.tooltip_with_action("New workspace", &crate::NewWorkspace, None)
        } else {
            button.tooltip("New workspace")
        };
        button
            .waiting(creating)
            .keeps_its_press()
            .on_click(cx.listener(move |t, _, window, cx| t.open_new_workspace(new_in.clone(), window, cx)))
    });
    drag::heading(row, Dragged::Project(project.id.clone()), cx)
        .when(counts.has_workspaces, |row| row.on_click(cx.listener(move |t, _, _, cx| t.toggle_project(&toggled, cx))))
        .test_support()
        .into_any_element()
}

impl AppView {
    pub(crate) fn toggle_project(&mut self, project: &ProjectId, cx: &mut Context<Self>) {
        self.sidebar.folding.insert(project.clone());
        crate::settings::change(cx, |settings| {
            if !settings.collapsed_projects.remove(project) {
                settings.collapsed_projects.insert(project.clone());
            }
        });
    }

    pub(crate) fn show_in_sidebar(&mut self, workspace: &WorkspaceId, cx: &mut Context<Self>) {
        let Some(project) = self.records().workspace(workspace).map(|w| w.project_id.clone()) else { return };
        if let Some(filter) = self.sidebar_filter(cx) {
            if filter == project && crate::settings::get(cx).sidebar_layout == super::Layout::Project {
                return;
            }
            if filter != project {
                crate::settings::change(cx, |s| s.sidebar_filter = None);
            }
        }
        if self.sidebar.sections.pinned.contains(workspace) {
            return;
        }
        let settings = crate::settings::get(cx);
        match settings.sidebar_layout {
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

    fn expand_project(&mut self, project: &ProjectId, cx: &mut Context<Self>) {
        if crate::settings::get(cx).collapsed_projects.contains(project) {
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
            crate::settings::change(cx, |s| s.sidebar_filter = Some(project.clone()));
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
    pub fn saved_project_order(cx: &gpui_kit::App) -> Vec<ProjectId> {
        crate::settings::get(cx).project_order
    }
}
