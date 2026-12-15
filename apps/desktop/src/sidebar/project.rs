use std::f32::consts::FRAC_PI_2;

use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Div, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement,
    Role, SharedString, StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, radians,
};
use look::{Hand as _, IconSizing as _, Typeset as _};
use protocol::model::{Project, ProjectId, WorkspaceId};

use super::drag::{Dragged, Dragging};
use super::{ROW_PAD, ROW_SIZE, has_line, lists, needs_a_look, row_icon};
use crate::app::AppView;
use crate::sides::{Side, Sidebar};

/// A collapsed project's name stands out while one of its workspaces needs a look. It has no mark, since what its
/// agents are doing isn't about the person.
pub(super) fn row(
    app: &AppView,
    project: &Project,
    collapsed: bool,
    out: f32,
    window: &Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let toggled = project.id.clone();
    let group = SharedString::from(format!("project-{}", project.id));
    let empty = !app.records().workspaces().iter().any(|w| w.project_id == project.id && has_line(w));
    let (text, muted, faint) = {
        let colors = look::colors(cx);
        (colors.text, colors.text_muted, colors.text_faint)
    };
    let chevron = (!empty).then(|| chevron(collapsed, out, group.clone(), faint, window));
    let its = app.records().workspaces().iter().filter(|w| w.project_id == project.id && lists(w));
    let to_look_at = if collapsed { its.filter(|w| needs_a_look(app, w, cx)).count() } else { 0 };
    let name_color = if to_look_at > 0 { text } else { muted };
    let name = div().min_w_0().truncate().typeset(look::Type::Body, window).emphasis().text_color(name_color);
    let to_look_at = (to_look_at > 0).then(|| needing_a_look(&project.id, to_look_at));
    let (dragged, this) = (Dragged(project.id.clone()), cx.weak_entity());
    h_flex()
        .id(ElementId::Name(group.clone()))
        .group(group)
        // An open hand rather than a pointing one, since the row can be dragged, whatever a press does.
        .grab()
        .on_drag(dragged, move |Dragged(project), grip, _, cx| {
            let dragging = Dragging::held(project.clone(), grip.y);
            let _ = this.update(cx, |app, cx| {
                app.sidebar.dragging = Some(dragging);
                cx.notify();
            });
            cx.new(|_| Dragged(project.clone()))
        })
        .when(!empty, |row| {
            row.role(Role::Button)
                .aria_label(project.name.clone())
                .aria_expanded(!collapsed)
                .on_click(cx.listener(move |t, _, _, cx| t.toggle_project(&toggled, cx)))
        })
        .w_full()
        .h(ROW_SIZE.height(window))
        .px(ROW_PAD)
        .gap(look::Space::Small)
        .child(row_icon(IconName::Folder, faint, window))
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(look::Space::XSmall)
                .child(name.child(project.name.clone()))
                .children(chevron),
        )
        .children(to_look_at)
        .child(new_workspace(app, project, cx))
        .test_support()
        .into_any_element()
}

fn new_workspace(app: &AppView, project: &Project, cx: &mut Context<AppView>) -> look::Button {
    let new_in = project.id.clone();
    let creating = app.busy.creating_in() == Some(&project.id);
    let button = look::icon_button(
        ElementId::Name(format!("new-in-{}", project.id).into()),
        look::ButtonKind::Quiet,
        look::ControlSize::Small,
        IconName::Plus,
    );
    let button = if app.is_connected() && app.current_project().as_ref() == Some(&project.id) {
        button.tooltip_with_action("New workspace", &crate::NewWorkspace, None)
    } else {
        button.tooltip("New workspace")
    };
    button
        .waiting(creating)
        // A left press stops here, so the row under it isn't pressed too, which would collapse the project, or
        // start dragging it.
        .keeps_its_press()
        .on_click(cx.listener(move |t, _, window, cx| t.open_new_workspace(new_in.clone(), window, cx)))
}

fn needing_a_look(project: &ProjectId, count: usize) -> look::Count {
    let says = if count == 1 { "1 workspace needs a look".into() } else { format!("{count} workspaces need a look") };
    look::count(look::CountKind::NeedsALook, count)
        .said(ElementId::Name(format!("project-needs-a-look-{project}").into()), says)
}

/// Shows under the pointer, so it's plain a press collapses the project, and while it's collapsed, so it isn't taken
/// for a project with no workspaces. It turns with the fold, by how far `out` the workspaces are.
fn chevron(collapsed: bool, out: f32, group: SharedString, color: Hsla, window: &Window) -> Div {
    let chevron = Icon::new(IconName::ChevronRight).sized(look::IconSize::Regular, window).text_color(color);
    let chevron = chevron.rotate(radians(FRAC_PI_2 * out));
    let chevron = div().flex_none().child(chevron);
    if collapsed { chevron } else { chevron.invisible().group_hover(group, Styled::visible) }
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
        self.expand_project(&project, cx);
    }

    fn expand_project(&mut self, project: &ProjectId, cx: &mut Context<Self>) {
        if crate::settings::get(cx).collapsed_projects.contains(project) {
            self.toggle_project(project, cx);
        }
    }

    pub(crate) fn reveal_project(&mut self, project: &ProjectId, cx: &mut Context<Self>) {
        let Some((_, group)) = self.sidebar.groups.iter().find(|(id, _)| id == project) else { return };
        self.sidebar_scroll.set_offset(gpui_kit::point(self.sidebar_scroll.offset().x, -group.start));
        if Side::Left.chosen(cx).sidebar == Sidebar::Hidden {
            Side::Left.toggle(cx);
        }
        self.expand_project(project, cx);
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
