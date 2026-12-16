use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{Anchor, AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div};
use look::{Lined as _, Typeset as _};

use super::{Control, Setting};

pub(super) fn select(id: &'static str, label: impl Into<SharedString>) -> look::Button {
    look::button(id, look::ButtonKind::Outlined, look::ControlSize::Regular, label)
}

pub(super) fn row(setting: &Setting, window: &mut Window, cx: &mut App) -> AnyElement {
    let control = match &setting.control {
        Control::Switch { is_on, set } => {
            // One that can't be read or changed just now shows off and can't be flipped.
            let on = is_on(cx);
            let set = set.clone();
            look::toggle(setting.name, on.unwrap_or(false))
                .accessibility_label(setting.name)
                .off(on.is_none())
                .on_flip(move |on: &bool, _, cx: &mut App| set(*on, cx))
                .into_any_element()
        }
        Control::Choice { id, chosen, menu } => {
            let menu = menu.clone();
            let chosen = chosen(cx);
            let named = format!("{}: {chosen}", setting.name);
            select(id, chosen)
                .accessibility_label(named)
                .menu(Anchor::TopRight, move |popup, window, cx| menu(popup, window, cx))
                .into_any_element()
        }
        Control::Microphone => return super::dictation_row::microphone_row(setting, window, cx),
        Control::Permission(permission) => super::permission_row::control(*permission, window, cx),
    };
    let status = setting.status_box.as_ref().and_then(|of| of(cx)).map(|status| status.draw(window, cx));
    self::setting(setting.name, setting.does, control, window, cx).children(status).into_any_element()
}

pub(super) fn setting(
    label: impl Into<SharedString>,
    note: impl Into<String>,
    control: impl IntoElement,
    window: &Window,
    cx: &App,
) -> gpui_kit::Div {
    preference(label.into(), note.into(), control, false, window, cx)
}

pub(super) fn preference(
    label: SharedString,
    note: String,
    control: impl IntoElement,
    problem: bool,
    window: &Window,
    cx: &App,
) -> gpui_kit::Div {
    let colors = look::colors(cx);
    let ink = if problem { colors.error } else { colors.text_muted };
    let text = v_flex().flex_1().min_w_0().gap(look::Space::XSmall).child(div().emphasis().child(label)).children(
        (!note.is_empty())
            .then(|| div().max_w(super::layout::HELP).typeset(look::Type::Detail, window).text_color(ink).child(note)),
    );
    v_flex()
        .w_full()
        .gap(look::Space::Medium)
        .py(look::Space::Large)
        .line_under(cx)
        .child(h_flex().gap(look::Space::Large).child(text).child(div().flex_none().child(control)))
}
