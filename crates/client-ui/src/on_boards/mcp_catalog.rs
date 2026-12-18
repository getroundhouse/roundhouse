use client_core::mcp_catalog::{ANALYSIS, DRIVE, Search, search};
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyElement, App, AppContext as _, IntoElement as _, ParentElement as _, Styled as _, Window};
use look::on_boards::Undecided;
use look::{BannerKind, ButtonKind, ControlSize, Dialog, Field, FieldKind, Space};

use crate::mcp_catalog::{Catalog, PERMISSIONS, PROMPT, detail};

#[derive(Clone, Copy)]
pub enum CatalogView {
    SearchOrPaste(&'static str),
    Drive,
    Analysis,
    Waiting,
}

fn field(
    id: &'static str,
    placeholder: &'static str,
    value: &'static str,
    kind: FieldKind,
    window: &mut Window,
    cx: &mut App,
) -> Field {
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value));
    look::field(id, &input, kind, ControlSize::Large).accessibility_label(placeholder)
}

fn combined(query: &'static str, window: &mut Window, cx: &mut App) -> Dialog {
    let input = field("mcp-url", PROMPT, query, FieldKind::Bare, window, cx);
    let found = search(query);
    let custom = found == Search::Custom;
    let browse = Catalog { project: "roundhouse", window, cx }
        .browse(input, &found, |_, _, _| {})
        .closes(look::button("catalog-cancel", ButtonKind::Quiet, ControlSize::Regular, "Cancel"));
    if !custom {
        return browse;
    }
    let name = field("catalog-name", "Name in this project", "", FieldKind::Boxed, window, cx);
    let modes = look::switch(look::SwitchKind::Tracked)
        .words("sign-in", "Sign in", true, |_, _| {})
        .words("key", "Key", false, |_, _| {})
        .words("none", "None", false, |_, _| {});
    let auth = h_flex().justify_between().child("Authentication").child(modes);
    browse
        .child(v_flex().gap(Space::Small).child("Name").child(name))
        .child(auth)
        .child(detail(PERMISSIONS, window, cx))
        .start(
            look::button("catalog-settings", ButtonKind::Borderless, ControlSize::Regular, "OAuth settings…").off(true),
        )
        .confirms(look::button("catalog-sign-in", ButtonKind::Main, ControlSize::Regular, "Sign in").off(true))
}

pub fn mcp_catalog(view: CatalogView, show: fn(Dialog, &Window, &App) -> AnyElement) -> Undecided {
    Undecided::new(move |window, cx| {
        let dialog = match view {
            CatalogView::SearchOrPaste(query) => combined(query, window, cx),
            CatalogView::Drive | CatalogView::Analysis => {
                let service = if matches!(view, CatalogView::Drive) { &DRIVE } else { &ANALYSIS };
                Catalog { project: "roundhouse", window, cx }
                    .connect(service, |_, _| {})
                    .child(detail(PERMISSIONS, window, cx))
                    .start(look::button(
                        "catalog-settings",
                        ButtonKind::Borderless,
                        ControlSize::Regular,
                        "OAuth settings…",
                    ))
                    .answer(look::button("catalog-back", ButtonKind::Quiet, ControlSize::Regular, "Back"))
                    .confirms(look::button("catalog-sign-in", ButtonKind::Main, ControlSize::Regular, "Sign in"))
            }
            CatalogView::Waiting => {
                return look::banner(BannerKind::Note)
                    .child("Approve Drive at accounts.google.com for drivemcp.googleapis.com to finish adding it to roundhouse.")
                    .answer(look::button("mcp-back", ButtonKind::Quiet, ControlSize::Small, "Back to setup"))
                    .answer(look::button("mcp-open-page", ButtonKind::Borderless, ControlSize::Small, "Reopen browser"))
                    .into_any_element();
            }
        };
        show(dialog, window, cx)
    })
}
