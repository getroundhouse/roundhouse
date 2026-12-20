use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window};
use look::{BarKind, BarSize, ButtonKind, Lined as _, Space, TabWidth};

use super::super::{ProviderPage, history};
use super::{ProviderView as P, back, button, heading, hint, muted, select, setting, status, title};
use crate::script::{shell_editor, shell_field};

pub(super) fn detail(page: P, window: &mut Window, cx: &mut App) -> Div {
    let header = v_flex()
        .gap(Space::Small)
        .child(h_flex().child(title("Linux sandbox", window)).child(button(
            "provider",
            ButtonKind::Quiet,
            "Provider settings",
        )))
        .child(muted("Microsandbox", cx));
    let top = v_flex().gap(Space::XLarge).child(h_flex().child(back("Machines"))).child(header);
    let custom = matches!(page, P::Larger | P::History);
    let (choice, note) = if custom {
        ("Custom  ·  6 CPUs  ·  10 GiB", "Applies to new roundhouse workspaces on Linux sandbox.")
    } else {
        ("Use provider default", "Standard  ·  4 CPUs  ·  8 GiB")
    };
    let size = setting("Workspace size", note, select("size", choice, window), window, cx);
    let tabs = look::bar(BarKind::Tabs, BarSize::Regular)
        .child(look::tab("image", "Base image", TabWidth::Fits).showing(page != P::History))
        .child(look::tab("history", "Build history", TabWidth::Fits).showing(page == P::History));
    let body = if page == P::History { history::page(ProviderPage::History, window, cx) } else { image(window, cx) };
    top.child(size).child(tabs).child(body)
}

fn image(window: &mut Window, cx: &mut App) -> Div {
    let state = h_flex()
        .gap(Space::Medium)
        .child(status("Image ready", true, window, cx))
        .child(muted("Built just now  ·  4.8 GiB on disk", cx).flex_1())
        .child(button("rebuild", ButtonKind::Outlined, "Rebuild"));
    let script = "set -e\n(cd roundhouse && cargo build --locked)\n(cd signals && pnpm install --frozen-lockfile)";
    let editor = shell_editor(script.into(), window, cx);
    let label = h_flex().child(heading("Image script", window).flex_1()).child(button(
        "agent",
        ButtonKind::Quiet,
        "Edit with an agent",
    ));
    v_flex()
        .gap(Space::Large)
        .child(state)
        .child(hint("roundhouse  2e329d7     ·     signals  b3af257", window, cx).pb(Space::Large).line_under(cx))
        .child(
            v_flex()
                .gap(Space::Small)
                .child(label)
                .child(muted("Runs once per build in the folder containing both repositories.", cx)),
        )
        .child(shell_field(&editor, false, window, cx))
}
