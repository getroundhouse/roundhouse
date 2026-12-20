//! A docked sidebar can be dragged. A temporary one covers the workspace until dismissed.

use gpui_kit::base::HandleEdge;
use gpui_kit::component::resizable::resize_handle;
use gpui_kit::{
    AnyElement, App, AppContext as _, Axis, Context, DragMoveEvent, Empty, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Pixels, Render, Styled as _, Window, div,
};
use look::{InRegion as _, Region};

use super::placement::{Change, Side, Sides, dismiss};
use crate::haptics;

#[derive(Clone, Copy)]
struct Resizing(Side);

impl Render for Resizing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub(crate) fn frame(side: Side, shown: Pixels, content: impl IntoElement, cx: &App) -> AnyElement {
    let (region, handle, edge) = match side {
        Side::Left => (Region::LeftSidebar, "left-sidebar-edge", HandleEdge::Trailing),
        Side::Right => (Region::RightSidebar, "right-sidebar-edge", HandleEdge::Leading),
    };
    if side.over(cx) {
        let panel = div().region(region).absolute().top_0().bottom_0().w(shown).occlude();
        let panel = match side {
            Side::Left => panel.left_0(),
            Side::Right => panel.right_0(),
        };
        // Catch the dismissing click before it can also act on something behind the sidebar.
        let left = Sides::of(cx).placed.shown.0;
        let backdrop = div().absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, |_, window, cx| {
            cx.stop_propagation();
            dismiss(cx);
            window.refresh();
        });
        return div().absolute().inset_0().left(-left).child(backdrop).child(panel.child(content)).into_any_element();
    }
    // Over the sidebar's own edge, so the line it draws is the one already there.
    let handle = resize_handle(handle, Axis::Horizontal)
        .inside(edge)
        .on_drag(Resizing(side), |drag, _, _, cx| cx.new(|_| *drag));
    let whole = div().absolute().top_0().bottom_0().w(side.width(cx)).child(content).child(handle);
    let whole = match side {
        Side::Left => whole.right_0(),
        Side::Right => whole.left_0(),
    };
    let frame = div().region(region).relative().flex_none().h_full().w(shown).overflow_hidden().child(whole);
    // A drag is told to every element that listens for it, wherever the pointer is, so each sidebar takes only a drag
    // of its edge.
    frame
        .on_drag_move(move |event: &DragMoveEvent<Resizing>, window, cx| {
            if event.drag(cx).0 != side {
                return;
            }
            let width = match side {
                Side::Left => event.event.position.x - event.bounds.left(),
                Side::Right => event.bounds.right() - event.event.position.x,
            };
            match side.drag_to(width, window.viewport_size().width, cx) {
                Change::Unchanged => {}
                Change::Dragged => window.refresh(),
                Change::ToUsual => {
                    haptics::align();
                    window.refresh();
                }
            }
        })
        .into_any_element()
}
