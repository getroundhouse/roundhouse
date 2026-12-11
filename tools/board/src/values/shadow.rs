use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};

/// Room round the sample for its shadow, which falls below it.
const ROOM: f32 = 24.0;

/// What `look` raises over the rest, with its one shadow.
pub(super) fn drawn(_: &Window, cx: &App) -> Div {
    div().p(px(ROOM)).child(look::raised(cx).w(px(200.0)).h(px(88.0)))
}
