use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px};
use look::{Button, ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, Space, Type, Typeset as _};

pub(super) const ADDRESS: &str = "oidc.kx7q3mzn1dyg5b8rcjw4tfeha6uo9s1ikx7q3mzn1dyg5b8rcjw4.hubs.example";
pub(super) const ROLE: &str = "arn:aws:iam::111122223333:role/roundhouse-agents";

pub(super) fn button(id: &'static str, kind: ButtonKind, words: &'static str) -> Button {
    look::button(id, kind, ControlSize::Regular, words)
}

pub(super) fn select(id: &'static str, chosen: &'static str, window: &Window) -> Button {
    button(id, ButtonKind::Outlined, chosen).after(Icon::new(Lucide::ChevronDown).sized(IconSize::Small, window))
}

pub(super) fn title(words: &'static str, window: &Window) -> Div {
    div().flex_1().min_w_0().typeset(Type::PageTitle, window).child(words)
}

pub(super) fn muted(words: impl Into<SharedString>, cx: &App) -> Div {
    div().text_color(look::colors(cx).text_muted).child(words.into())
}

/// As the app's Settings draws a row, with what belongs under it across the row's whole width.
pub(super) fn setting(
    label: &'static str,
    note: &'static str,
    control: impl IntoElement,
    window: &Window,
    cx: &App,
) -> Div {
    let text = v_flex()
        .flex_1()
        .min_w_0()
        .gap(Space::XSmall)
        .child(div().emphasis().child(label))
        .child(muted(note, cx).max_w(px(600.0)).typeset(Type::Detail, window));
    v_flex()
        .w_full()
        .gap(Space::Medium)
        .py(Space::Large)
        .line_under(cx)
        .child(h_flex().gap(Space::Large).child(text).child(div().flex_none().child(control)))
}

/// The whole address, which wraps where there's no room for it on one line.
pub(super) fn address(window: &Window, cx: &App) -> Div {
    h_flex().gap(Space::Small).child(div().min_w_0().typeset_code(window, cx).child(ADDRESS)).child(look::copy_button(
        "copy-address",
        ADDRESS,
        "Copy address",
        window,
        cx,
    ))
}

pub(super) fn working(words: &'static str, window: &Window, cx: &App) -> Div {
    let icon = Icon::new(gpui_kit::assets::IconName::CircleCheck).sized(IconSize::Regular, window);
    h_flex().gap(Space::Small).child(icon.text_color(look::colors(cx).done)).child(words)
}
