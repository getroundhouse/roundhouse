//! The account panel in Agents and the link under a chat’s context meter.

use gpui_kit::component::h_flex;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Styled as _, Window, div};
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

pub fn panel(
    view: Panel<'_>,
    refused: Option<String>,
    can_ask: bool,
    close: impl Fn(&mut Window, &mut App) + 'static,
    proceed: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let (title, lead) = words(view);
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
    let panel = look::card(look::CardKind::Inset, look::CardWidth::Fills).roomy();
    if matches!(view, Panel::Connect) && refused.is_none() {
        let row = h_flex()
            .w_full()
            .flex_wrap()
            .gap(Space::Large)
            .child(div().min_w_0().emphasis().child(title))
            .child(buttons.flex_none().ml_auto());
        return panel.child(row).into_any_element();
    }
    let mut panel = panel.heading(look::card_heading(title));
    if let Some(lead) = lead {
        panel = panel.under_heading(div().text_color(colors.text_muted).child(lead));
    }
    let problem = if matches!(view, Panel::Declined) {
        Some("To continue, allow Roundhouse to use your plan in ChatGPT.".to_string())
    } else {
        refused
    };
    if let Some(problem) = problem {
        use gpui_kit::{InteractiveElement as _, Role, StatefulInteractiveElement as _, TestSupportExt as _};
        let alert = div().id("plan-refused").role(Role::Alert).aria_label(problem.clone());
        panel = panel.child(alert.text_color(colors.error).child(problem).test_support());
    }
    panel.child(buttons).into_any_element()
}

fn words(view: Panel<'_>) -> (String, Option<String>) {
    match view {
        Panel::Connect | Panel::Declined => ("Use your ChatGPT plan with Codex".into(), None),
        Panel::Waiting => (
            "Finish signing in with ChatGPT".into(),
            Some("Choose your account and workspace, then allow Roundhouse to use your plan.".into()),
        ),
        Panel::Confirm(name) => (
            "You’re using your ChatGPT plan".into(),
            Some(format!("Codex uses the plan or credits for {name}. Manage limits in ChatGPT settings.")),
        ),
        Panel::Renew(name) => (
            format!("Renew {name}"),
            Some("Sign in to the same ChatGPT account and workspace to keep your chats connected.".into()),
        ),
    }
}
