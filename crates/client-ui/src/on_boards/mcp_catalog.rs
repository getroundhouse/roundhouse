use client_core::mcp_catalog::{ANALYSIS, DRIVE, Search, search};
use client_core::tool_server_edits::{Does, Way};
use gpui_kit::component::input::InputState;
use gpui_kit::{AnyElement, App, AppContext as _, IntoElement as _, ParentElement as _, Window};
use look::Dialog;
use look::on_boards::Undecided;

use crate::mcp_catalog::{self as catalog, Approval, Catalog, NAME, PERMISSIONS, PROMPT};

#[derive(Clone, Copy)]
pub enum CatalogView {
    SearchOrPaste(&'static str),
    Drive,
    Analysis,
    Waiting,
}

const PROJECT: &str = "roundhouse";

fn combined(query: &'static str, window: &mut Window, cx: &mut App) -> Dialog {
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(PROMPT).default_value(query));
    let found = search(query);
    let browse = Catalog { project: PROJECT, window, cx }
        .browse(catalog::search_field(&input), &found, |_, _, _| {})
        .closes(catalog::cancel());
    if found != Search::Custom {
        return browse;
    }
    let name = cx.new(|cx| InputState::new(window, cx).placeholder(NAME));
    let fields = catalog::fields(catalog::custom_name(&name))
        .child(catalog::authentication(Way::SignIn, |_, _, _| {}))
        .child(catalog::note(PERMISSIONS.into(), window, cx));
    browse
        .child(fields)
        .start(catalog::oauth_settings().off(true))
        .confirms(catalog::submit(Does::SignIn, false).off(true))
}

pub fn mcp_catalog(view: CatalogView, show: fn(Dialog, &Window, &App) -> AnyElement) -> Undecided {
    Undecided::new(move |window, cx| {
        let dialog = match view {
            CatalogView::SearchOrPaste(query) => combined(query, window, cx),
            CatalogView::Drive | CatalogView::Analysis => {
                let service = if matches!(view, CatalogView::Drive) { &DRIVE } else { &ANALYSIS };
                Catalog { project: PROJECT, window, cx }
                    .connect(service, |_, _| {})
                    .child(catalog::note(PERMISSIONS.into(), window, cx))
                    .start(catalog::oauth_settings())
                    .answer(catalog::back())
                    .confirms(catalog::submit(Does::SignIn, false))
            }
            CatalogView::Waiting => {
                let approval = Approval {
                    project: PROJECT,
                    name: DRIVE.project_name(),
                    host: "drivemcp.googleapis.com",
                    page: "accounts.google.com",
                    action: Does::Add,
                    back_to_setup: true,
                };
                return approval.banner(|_, _| {}, |_, _| {}).into_any_element();
            }
        };
        show(dialog, window, cx)
    })
}
