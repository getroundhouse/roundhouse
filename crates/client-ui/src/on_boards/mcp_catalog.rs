use client_core::mcp_catalog::{ANALYSIS, DRIVE, Search, search};
use client_core::tool_server_edits::{Does, Way};
use gpui_kit::component::input::InputState;
use gpui_kit::{AnyElement, App, AppContext as _, IntoElement as _, ParentElement as _, Window};
use look::on_boards::Undecided;
use look::{ControlSize, Dialog, DialogWidth, FieldKind, FieldNote};

use crate::mcp_catalog::{self as catalog, Approval, Catalog, NAME, PERMISSIONS, PROMPT};

#[derive(Clone, Copy)]
pub enum CatalogView {
    SearchOrPaste(&'static str),
    Drive,
    Analysis,
    Name(CatalogName),
    Waiting,
}

#[derive(Clone, Copy)]
pub enum CatalogName {
    SecondAccount,
    Duplicate,
    SameForAgents,
    SamePrefix,
}

const PROJECT: &str = "roundhouse";

fn details(example: CatalogName, window: &mut Window, cx: &mut App) -> Dialog {
    let mut field = |id: &'static str, label: &'static str, value: &'static str, cx: &mut App| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        look::field(id, &input, FieldKind::Boxed, ControlSize::Regular).accessibility_label(label)
    };
    let mut name = |value| field("mcp-name", "Name", value, cx);
    let gmail = "https://gmailmcp.googleapis.com/mcp/v1";
    let (input, url) = match example {
        CatalogName::SecondAccount => (name("Gmail 2"), gmail),
        CatalogName::Duplicate => (name("Gmail").correction("Name taken"), gmail),
        CatalogName::SameForAgents => (
            name("Design Docs").correction("Name taken").note(FieldNote::Guidance(
                "Agents read this as “Design_Docs”. Add a word to distinguish it.".into(),
            )),
            "https://docs.example/mcp",
        ),
        CatalogName::SamePrefix => (
            name("Production deployments and release alerts for Berlin").note(FieldNote::Error(
                "The first 32 characters match “Production deployments and release alerts for London”. Change the start of this name.".into(),
            )),
            "https://alerts.example/mcp",
        ),
    };
    let taken = !matches!(example, CatalogName::SecondAccount);
    let fields = catalog::fields(input)
        .child(catalog::labelled("URL", field("mcp-url", "URL", url, cx)))
        .child(catalog::authentication(Way::SignIn, |_, _, _| {}))
        .child(catalog::note("Sign in checks whether you need to supply an OAuth client.".into(), window, cx));
    look::dialog("Add MCP server")
        .lead(format!("Only agents in {PROJECT} will get these tools."))
        .width(DialogWidth::Wide)
        .child(fields)
        .start(catalog::oauth_settings().off(taken))
        .closes(catalog::cancel())
        .confirms(catalog::submit(Does::SignIn, false).off(taken))
}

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
            CatalogView::Name(example) => details(example, window, cx),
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
