use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled, Window, div,
};

use crate::{ControlSize, Corner, EDGE, Hand as _, Input, Shaped as _, colors, tooltip_words};

/// A small control, so it grows on a handheld as the text beside it does. `label` names it in its tooltip and to
/// assistive apps. The kit's copy button keeps the arrow, so the hand is asked for by a layer over it, which lets every
/// press through.
pub fn copy_button(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    label: &'static str,
    window: &Window,
    cx: &App,
) -> Div {
    let copy = Clipboard::new(id).value(value).accessibility_label(label);
    let size = ControlSize::Small;
    let copy = copy.with_size(Size::Size(size.height(window))).icon_size(Size::Size(size.icon().size(window)));
    let copy = copy.when_some(tooltip_words(label, window), Clipboard::tooltip);
    in_the_cutout(div().opacity(SHOWN).child(copy), cx)
}

/// How much of the icon shows, so it's quieter than the text it's beside.
pub(crate) const SHOWN: f32 = 0.8;

/// A surround in the pane's colour that reaches past the button without taking room, so it stands apart from a bubble
/// it overlaps without drawing an edge.
pub fn in_the_cutout(button: impl IntoElement, cx: &App) -> Div {
    let cutout = div().absolute().inset(-EDGE).corners(Corner::Control).bg(colors(cx).pane);
    div().relative().child(cutout).child(button).child(div().absolute().inset_0().hand())
}

/// A copy button shown while the pointer is over `group`, or over the button itself, for one that reaches past `group`.
/// `None` under touch, where a long press copies instead, with [`crate::RightClickMenu::copied_by_a_long_press`].
pub fn copy_button_shown_while_over(
    group: impl Into<SharedString>,
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    label: &'static str,
    window: &Window,
    cx: &App,
) -> Option<Div> {
    let group = group.into();
    (Input::of(window) == Input::Pointer).then(|| {
        copy_button(id, value, label, window, cx).invisible().group_hover(group, Styled::visible).hover(Styled::visible)
    })
}
