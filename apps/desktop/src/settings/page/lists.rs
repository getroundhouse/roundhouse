use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::{Lined as _, Typeset as _};

pub(super) fn heading(
    name: impl Into<SharedString>,
    badge: Option<look::Badge>,
    says: impl Into<SharedString>,
    action: Option<AnyElement>,
    window: &Window,
    cx: &App,
) -> Div {
    let name = h_flex().gap(look::Space::Small).child(div().emphasis().child(name.into())).children(badge);
    let said = v_flex().flex_1().min_w_0().gap(look::Space::XSmall).child(name).child(
        div()
            .max_w(super::layout::HELP)
            .typeset(look::Type::Detail, window)
            .text_color(look::colors(cx).text_muted)
            .child(says.into()),
    );
    h_flex().items_end().justify_between().gap(look::Space::XLarge).pb(look::Space::Medium).child(said).children(action)
}

pub(super) fn list(cx: &App) -> Div {
    v_flex().line_over(cx)
}

pub(super) fn said_in_the_list(
    id: &'static str,
    said: SharedString,
    window: &Window,
    cx: &App,
) -> impl IntoElement + use<> {
    let colors = look::colors(cx);
    div()
        .id(id)
        .py(look::Space::Large)
        .line_under(cx)
        .typeset(look::Type::Body, window)
        .text_color(colors.text_muted)
        .child(said)
        .test_support()
}

pub(super) fn default_badge() -> look::Badge {
    look::badge(look::BadgeKind::Plain, "Default")
}
