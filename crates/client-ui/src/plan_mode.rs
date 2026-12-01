//! How a composer shows plan mode in every app: in copper, over plan mode's texture. Each app lays out its own
//! composer and puts these in it.

use gpui_kit::{
    App, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Role, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, div,
};

/// What plan mode is called, in a menu and where a composer says it's on.
pub const LABEL: &str = "Plan mode";

/// A composer's surface and edge, where `edge` is its edge outside plan mode.
pub fn colors(planning: bool, edge: Hsla, cx: &App) -> (Hsla, Hsla) {
    let surface = look::colors(cx).inset;
    if planning { look::plan_colors(surface, cx) } else { (surface, edge) }
}

/// Plan mode's texture, filling a composer whose corners are `corner`. It's the composer's first child, so what's typed
/// is drawn over it, and the composer is `relative`. It's named, so assistive apps can say what it shows.
pub fn texture(corner: look::Corner, cx: &App) -> impl IntoElement + use<> {
    div()
        .id("plan-texture")
        .role(Role::Status)
        .aria_label(LABEL)
        .absolute()
        .inset_0()
        .child(look::plan_texture(cx, corner))
        .test_support()
}
