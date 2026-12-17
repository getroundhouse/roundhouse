//! Sign-in actions in Agents and the usage link under a chat’s context meter.

use gpui_kit::component::h_flex;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Styled as _, Window};
use look::{ButtonKind, ControlSize, Space, Typeset as _};

#[derive(Clone, Copy)]
pub enum Panel<'a> {
    Connect,
    Waiting,
    Declined,
    Confirm(&'a str),
    Renew(&'a str),
}

fn manage() -> look::Button {
    look::button("manage-plan", ButtonKind::Borderless, ControlSize::Small, "Manage usage")
        .on_click(|_, _, cx| cx.open_url("https://chatgpt.com/settings/usage"))
}

pub fn usage(window: &Window, cx: &App) -> AnyElement {
    h_flex()
        .gap(Space::Small)
        .typeset(look::Type::Detail, window)
        .text_color(look::colors(cx).text_muted)
        .child("Using ChatGPT plan")
        .child(manage())
        .into_any_element()
}

pub fn sign_in_buttons(
    view: Panel<'_>,
    can_ask: bool,
    close: impl Fn(&mut Window, &mut App) + 'static,
    proceed: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui_kit::Div {
    let mut buttons = h_flex().justify_end().gap(Space::Small);
    if matches!(view, Panel::Confirm(_)) {
        let done = look::button("got-it", ButtonKind::Main, ControlSize::Regular, "Got it");
        buttons = buttons.child(manage()).child(done.on_click(move |_, window, cx| close(window, cx)));
    } else {
        let cancel = look::button("cancel", ButtonKind::Outlined, ControlSize::Regular, "Cancel");
        buttons = buttons.child(cancel.on_click(move |_, window, cx| close(window, cx)));
        if !matches!(view, Panel::Waiting) {
            let go = look::button("continue-chatgpt", ButtonKind::Main, ControlSize::Regular, "Continue with ChatGPT");
            buttons = buttons.child(go.off(!can_ask).on_click(move |_, window, cx| proceed(window, cx)));
        }
    }
    buttons
}
