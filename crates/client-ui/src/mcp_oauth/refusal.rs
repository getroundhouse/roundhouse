use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::{Corner, IconSize, IconSizing as _, Shaped as _, Space, Strength, Type, Typeset as _};

pub(super) fn message(words: String, window: &Window, cx: &App) -> impl IntoElement + use<> {
    let colors = look::colors(cx);
    let icon = Icon::new(IconName::CircleX).sized(IconSize::Large, window).text_color(colors.error);
    let message = h_flex()
        .w_full()
        .items_start()
        .typeset(Type::Body, window)
        .text_color(colors.text)
        .gap(Space::Medium)
        .corners(Corner::Card)
        .bg(Strength::XSoft.of(colors.error))
        .p(Space::Medium)
        .child(div().flex_none().pt(Space::XSmall).child(icon))
        .child(div().flex_1().min_w_0().child(words.clone()));
    div().id("oauth-problem").role(Role::Status).aria_label(words).child(message).test_support()
}
