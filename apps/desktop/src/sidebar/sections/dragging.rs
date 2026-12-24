use gpui_kit::{
    AnyElement, AppContext as _, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    Point, Render, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use look::{Hand as _, Shaped as _, Typeset as _};
use protocol::client::sidebar::{Edit, SectionId};
use protocol::model::{Workspace, WorkspaceId};

use super::super::LIST_PAD;
use crate::app::AppView;
use crate::sides::Side;

pub(in super::super) struct Drag {
    id: WorkspaceId,
    from: Option<SectionId>,
}

impl Drag {
    fn dropped_on(&self, section: Option<SectionId>) -> Option<Edit> {
        (self.from != section).then(|| Edit::Move { workspace: self.id.clone(), section })
    }
}

pub(in super::super) fn draggable(
    content: AnyElement,
    workspace: &Workspace,
    section: Option<SectionId>,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let drag = Drag { id: workspace.id.clone(), from: section.clone() };
    let label = workspace.label().to_string();
    let row = div()
        .id(ElementId::Name(format!("drag-workspace-{}", workspace.id).into()))
        .w_full()
        .child(content)
        .grab()
        .on_drag(drag, move |_, grip, _, cx| {
            let widest = Side::Left.width(cx) - LIST_PAD.size() * 2.0;
            cx.new(|_| Preview { label: label.clone(), grip, widest })
        });
    drop_target(row.into_any_element(), section, cx)
}

/// Unsorted takes a workspace out of its section.
pub(in super::super) fn drop_target(
    content: AnyElement,
    section: Option<SectionId>,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let target = section.clone();
    let brand = look::colors(cx).brand;
    div()
        .w_full()
        .corners(look::Corner::Control)
        .child(content)
        .drag_over::<Drag>(move |style, drag, _, _| {
            if drag.from == target {
                return style;
            }
            style.bg(look::Strength::Medium.of(brand))
        })
        .on_drop(cx.listener(move |app, drag: &Drag, _, cx| {
            if let Some(edit) = drag.dropped_on(section.clone()) {
                app.edit_sidebar(edit, cx);
            }
        }))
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
        let workspace = WorkspaceId::from("station");
        let routes = SectionId::from("routes");
        let fares = SectionId::from("fares");
        let drag = Drag { id: workspace.clone(), from: Some(routes.clone()) };

        assert_eq!(drag.dropped_on(Some(routes)), None);
        assert_eq!(
            drag.dropped_on(Some(fares.clone())),
            Some(Edit::Move { workspace: workspace.clone(), section: Some(fares) })
        );
        assert_eq!(drag.dropped_on(None), Some(Edit::Move { workspace, section: None }));
    }
}
