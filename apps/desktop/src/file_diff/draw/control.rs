use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity, Window, div,
};
use look::{Hand as _, IconSizing as _, Shaped as _};
use protocol::model::DiffSide;

use super::super::FileDiff;
use super::super::draft::LineAt;

/// The button in a line's gutter that adds a comment to it, there on every line in view to be clicked, and showing
/// on the line the pointer is over and on the line a comment is being written on.
pub(in super::super) fn add_button(
    (side, line): (DiffSide, u32),
    shown: bool,
    view: WeakEntity<FileDiff>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let path = view.upgrade().and_then(|diff| diff.read(cx).path.clone()).unwrap_or_default();
    let at = LineAt { path, side, line };
    let name = match side {
        DiffSide::Old => "old",
        DiffSide::New | DiffSide::Unknown => "new",
    };
    let button = div()
        .id(ElementId::Name(format!("add-comment-{name}-{line}").into()))
        .test_support()
        .size(look::CodeLines::File.height(window))
        .flex()
        .items_center()
        .justify_center()
        .corners(look::Corner::Control)
        .bg(colors.main)
        .text_color(colors.on_main)
        .hand()
        .when(!shown, |button| button.opacity(0.0))
        .child(Icon::new(IconName::Plus).sized(look::IconSize::Small, window))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            let _ = view.update(cx, |t, cx| t.start_comment(at.clone(), window, cx));
        });
    // At the gutter's end, over the sign, just before the code.
    div().size_full().flex().justify_end().child(button).into_any_element()
}
