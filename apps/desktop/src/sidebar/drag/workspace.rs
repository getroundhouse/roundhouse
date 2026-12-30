use std::collections::HashMap;

use gpui_kit::{
    AnyElement, AppContext as _, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    Point, Render, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use look::{Hand as _, Shaped as _, Typeset as _};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::client::sidebar::Edit;
use protocol::model::WorkspaceId;

use super::super::grouping::{Bucket, Group};
use super::super::{LIST_PAD, Line};
use crate::app::AppView;
use crate::sides::Side;

#[derive(Clone)]
pub(in super::super) struct Drag {
    pub(in super::super) id: WorkspaceId,
    pub(in super::super) pinned: bool,
}

pub(in super::super) struct Targets {
    pub(in super::super) first_pin: bool,
    pub(in super::super) lines: HashMap<Line, Action>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) enum Action {
    Pin(bool),
    Move(Option<usize>),
}

impl Action {
    pub(in super::super) fn for_drop(pinned: bool, home: Bucket, target: Bucket) -> Option<Self> {
        if target == home {
            return pinned.then_some(Self::Pin(false));
        }
        match target {
            Bucket::Pinned => (!pinned).then_some(Self::Pin(true)),
            Bucket::Section(index) => Some(Self::Move(Some(index))),
            Bucket::Automatic(Group::Unsorted) => Some(Self::Move(None)),
            Bucket::Project(_) | Bucket::Automatic(_) => None,
        }
    }
}

pub(in super::super) fn draggable(
    content: AnyElement,
    workspace: &WorkspaceRow,
    pinned: bool,
    cx: &Context<AppView>,
) -> AnyElement {
    let drag = Drag { id: workspace.id.clone(), pinned };
    let this = cx.weak_entity();
    let label = workspace.label().to_string();
    div()
        .id(ElementId::Name(format!("drag-workspace-{}", workspace.id).into()))
        .w_full()
        .child(content)
        .grab()
        .on_drag(drag, move |drag, grip, _, cx| {
            let _ = this.update(cx, |app, cx| {
                app.sidebar.workspace_drag = Some(drag.clone());
                cx.notify();
            });
            let widest = Side::Left.width(cx) - LIST_PAD.size() * 2.0;
            cx.new(|_| Preview { label: label.clone(), grip, widest })
        })
        .into_any_element()
}

pub(in super::super) fn drop_target(
    content: AnyElement,
    action: Action,
    app: &AppView,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let Some(drag) = &app.sidebar.workspace_drag else { return content };
    let edit = match action {
        Action::Pin(pinned) => Edit::Pin { workspace: drag.id.clone(), pinned },
        Action::Move(index) => Edit::Move {
            workspace: drag.id.clone(),
            section: index.map(|i| app.sidebar.sections.sections[i].id.clone()),
        },
    };
    let brand = look::colors(cx).brand;
    div()
        .w_full()
        .corners(look::Corner::Control)
        .child(content)
        .drag_over::<Drag>(move |style, _, _, _| style.bg(look::Strength::Medium.of(brand)))
        .on_drop(cx.listener(move |app, _: &Drag, _, cx| app.edit_sidebar(edit.clone(), cx)))
        .into_any_element()
}

struct Preview {
    label: String,
    grip: Point<Pixels>,
    widest: Pixels,
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = look::over(cx).max_w(self.widest).p(look::Space::Small).typeset(look::Type::Body, window);
        // Keep the destination visible even when the drag started at the far end of a long name.
        div()
            .pl(self.grip.x + look::Space::Small.size())
            .pt(self.grip.y)
            .child(panel.child(div().truncate().child(self.label.clone())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_a_workspace_moves_it_between_sections_or_back_to_unsorted() {
        let routes = Bucket::Section(0);
        assert_eq!(Action::for_drop(false, routes, routes), None);
        assert_eq!(Action::for_drop(false, routes, Bucket::Section(1)), Some(Action::Move(Some(1))));
        assert_eq!(Action::for_drop(false, routes, Bucket::Automatic(Group::Unsorted)), Some(Action::Move(None)));
    }

    #[test]
    fn a_pin_can_only_return_to_its_own_project_status_or_date() {
        for (home, other) in [
            (Bucket::Project(0), Bucket::Project(1)),
            (Bucket::Automatic(Group::Working), Bucket::Automatic(Group::Idle)),
            (Bucket::Automatic(Group::Today), Bucket::Automatic(Group::Yesterday)),
            (Bucket::Section(0), Bucket::Pinned),
        ] {
            assert_eq!(Action::for_drop(true, home, other), None);
            assert_eq!(Action::for_drop(true, home, home), Some(Action::Pin(false)));
        }
    }
}
