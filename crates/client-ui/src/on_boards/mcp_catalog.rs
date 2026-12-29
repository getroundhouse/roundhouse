use client_core::mcp_catalog::{ANALYSIS, DRIVE, Search, Service, search};
use client_core::tool_server_edits::{Does, Way, name_conflict};
use gpui_kit::component::input::InputState;
use gpui_kit::{AnyElement, App, AppContext as _, ParentElement as _, Window};
use look::on_boards::Undecided;
use look::{ControlSize, Dialog, DialogWidth, FieldKind};
use protocol::model::ToolServerName;

use crate::mcp_catalog::{self as catalog, Catalog, NAME, PERMISSIONS, PROMPT};

#[derive(Clone, Copy)]
pub enum CatalogView {
    SearchOrPaste(&'static str),
    Drive,
    Checking,
    Analysis,
    Name(CatalogName),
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
    let gmail = "https://gmailmcp.googleapis.com/mcp/v1";
    let (value, existing, url) = match example {
        CatalogName::SecondAccount => ("Gmail 2", "Gmail", gmail),
        CatalogName::Duplicate => ("Gmail", "Gmail", gmail),
        CatalogName::SameForAgents => ("Design Docs", "Design_Docs", "https://docs.example/mcp"),
        CatalogName::SamePrefix => (
            "Production deployments and release alerts for Berlin",
            "Production deployments and release alerts for London",
            "https://alerts.example/mcp",
        ),
    };
    let existing = ToolServerName::stored(existing.to_owned());
    let conflict = name_conflict(value, std::iter::once(&existing));
    let taken = conflict.is_some();
    let fields = catalog::fields(field("mcp-name", "Name", value, cx), conflict)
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
    let fields = catalog::fields(catalog::custom_name(&name), None)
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
                connection(service, None, window, cx)
            }
            CatalogView::Checking => Catalog { project: PROJECT, window, cx }
                .connect(&DRIVE, true, |_, _| {})
                .child(catalog::note(PERMISSIONS.into(), window, cx))
                .start(catalog::oauth_settings().off(true))
                .closes(catalog::cancel())
                .confirms(catalog::checking()),
            CatalogView::Name(example) => details(example, window, cx),
        };
        show(dialog, window, cx)
    })
}

pub(super) fn connection(service: &Service, reason: Option<String>, window: &Window, cx: &App) -> Dialog {
    let mut dialog = Catalog { project: PROJECT, window, cx }.connect(service, false, |_, _| {}).child(catalog::note(
        PERMISSIONS.into(),
        window,
        cx,
    ));
    if let Some(why) = reason {
        dialog = dialog.child(crate::mcp_sign_in::explanation("mcp-refused", why, window, cx));
    }
    dialog.start(catalog::oauth_settings()).answer(catalog::back()).confirms(catalog::submit(Does::SignIn, false))
}
