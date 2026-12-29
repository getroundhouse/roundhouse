#![cfg(test)]

use std::path::PathBuf;

use gpui_kit::TestAppContext;
use protocol::client::tool_sign_ins::{ToolSignInBegun, ToolSignInReturned, ToolSignInTo, redirect};
use protocol::model::{ToolServer, ToolServerAuth, ToolServerAuthGiven, ToolServerId, ToolServerUrl, ToolSignInStatus};
use test_hub::{
    TestHub, ToolServerAsks, ToolServerPage, ToolServerPerson, ToolServerRefreshing, ToolServerScript,
    ToolServerStandIn,
};
use url::Url;

use super::git_app::label_of;
use super::open_settings;
use super::tool_servers::{KEY_WAY, NONE_WAY, SIGN_IN_CHOSEN, choose, fill_in, more, named, row, type_in};
use crate::support::{SentBack, Ui, direct_source_six, files_holding, redirect_of, wait_until};

pub(super) const WORKS: ToolServerAuth = ToolServerAuth::SignIn { status: ToolSignInStatus::Works };
pub(super) const NEEDS_SIGN_IN: ToolServerAuth = ToolServerAuth::SignIn { status: ToolSignInStatus::NeedsSignIn };

pub(super) fn project_hub() -> TestHub {
    let hub = TestHub::new();
    hub.project("roundhouse");
    hub
}

pub(super) fn to_servers(ui: &mut Ui<'_>) {
    open_settings(ui);
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    ui.wait("Add server to be on", |ui| ui.on("mcp-add"));
}

/// Opens the app on the MCP servers page of Settings, once the hub's records have arrived, so Add server is on.
pub(super) fn in_servers<'a>(cx: &'a mut TestAppContext, hub: &TestHub) -> Ui<'a> {
    let mut ui = Ui::open_on_six(cx, hub);
    to_servers(&mut ui);
    ui
}

pub(super) fn added_elsewhere(
    hub: &TestHub,
    id: &str,
    name: &str,
    url: &str,
    auth: ToolServerAuthGiven,
) -> ToolServerId {
    use protocol::client::project_tool_servers::ProjectToolServerAdd;
    use protocol::client::tool_server_checks::ToolServerToCheck;
    use protocol::client::tool_server_saves::{SaveWhen, ToolServerSave, ToolServerSaved};
    use protocol::client::tool_servers::ToolServerAdd;
    let add = ToolServerAdd { id: id.into(), name: name.into(), url: url.into(), auth };
    let of = ToolServerToCheck::AddToProject(ProjectToolServerAdd { project: "repo-1".into(), add });
    let save = ToolServerSave { id: id.into(), of, when: SaveWhen::Anyway };
    let ToolServerSaved::Saved { server } = hub.connect("elsewhere").unwrap().call(save).unwrap() else {
        panic!("server not saved")
    };
    server.id
}

/// The servers' names as the hub says when asked, rather than as the app shows them.
pub(super) fn the_hubs(hub: &TestHub) -> Vec<String> {
    hub.connect("test").unwrap().records().unwrap().tool_servers.iter().map(|server| server.name.to_string()).collect()
}

pub(super) fn open_to_anyone() -> ToolServerStandIn {
    TestHub::start_tool_server(ToolServerScript { asks: ToolServerAsks::Nothing, ..ToolServerScript::default() })
}

/// A stand-in whose tokens end soon, so the next renewal check renews one.
pub(super) fn with_short_tokens() -> ToolServerStandIn {
    TestHub::start_tool_server(ToolServerScript { lasts: Some(60), ..ToolServerScript::default() })
}

/// Where the stand-in sends someone back to from `page`, once they've done on it what the script says.
pub(super) fn sent_back_to(stand_in: &ToolServerStandIn, page: &str) -> SentBack {
    SentBack { to: redirect_of(page), query: stand_in.visit(&ToolServerPage::new(page)) }
}

/// Signs in to the stand-in from another client, and returns the server that adds.
pub(crate) fn signed_in_elsewhere(hub: &TestHub, stand_in: &ToolServerStandIn) -> ToolServerId {
    let (client, id) = (hub.connect("elsewhere").unwrap(), client_core::new_tool_sign_in_id());
    let to = ToolSignInTo::NewInProject {
        project: "repo-1".into(),
        id: "t".into(),
        name: "Linear".into(),
        url: stand_in.server().as_str().to_string(),
    };
    let begun = client.tool_sign_in_start(&id, to, redirect(17867)).unwrap();
    let ToolSignInBegun::Page { page } = begun else { panic!("{begun:?}") };
    let returned = stand_in.visit(&ToolServerPage::new(page.as_str()));
    client.tool_sign_in_finish(&id, ToolSignInReturned::new(returned)).unwrap().id
}

pub(super) fn refuses_to_renew(stand_in: &ToolServerStandIn) {
    stand_in.change(|script| script.refreshing = ToolServerRefreshing::Refused("invalid_grant"));
}

fn until_stopped(page: &str) {
    let to = Url::parse(&redirect_of(page)).unwrap();
    let at = (to.host_str().unwrap().to_string(), to.port().unwrap());
    wait_until("the listener to stop", || std::net::TcpStream::connect(&at).is_err());
}

pub(super) fn page_opened(ui: &mut Ui<'_>, before: Option<&str>) -> String {
    ui.wait("the server's page", |ui| ui.cx.opened_url().as_deref() != before && ui.has("mcp-open-page"));
    ui.cx.opened_url().unwrap()
}

pub(super) fn refused(ui: &mut Ui<'_>) -> String {
    ui.wait("why", |ui| ui.has("mcp-refused"));
    label_of(ui, "mcp-refused")
}

pub(super) fn auth_of(ui: &Ui<'_>, name: &str) -> Option<ToolServerAuth> {
    named(ui, name).map(|server| server.auth)
}

#[gpui_kit::test]
fn a_server_is_added_once_its_sign_in_is_approved_in_the_browser_whatever_the_window_shows(cx: &mut TestAppContext) {
    let (hub, serving) = (project_hub(), TestHub::start_tool_server(ToolServerScript::default()));
    hub.project("other");
    let (client_dir, source) = direct_source_six(&hub);
    let mut ui = Ui::open_on_source(cx, source);
    to_servers(&mut ui);
    fill_in(&mut ui, "Linear", serving.server().as_str());
    assert!(ui.has("mcp-way-sign-in"));

    ui.click("mcp-panel-go");

    let page = page_opened(&mut ui, None);
    assert_eq!(label_of(&mut ui, "mcp-open-page"), "Waiting for approval. Reopen approval at 127.0.0.1");
    assert!(ui.off("mcp-add") && !ui.has("mcp-none-added"));
    let back = sent_back_to(&serving, &page);
    let another = SentBack { to: back.to.clone(), query: "code=a-made-up-code&state=another".to_string() };
    assert_eq!(another.follow().status, 400);
    ui.click("settings-back");
    open_settings(&mut ui);
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    ui.wait("its approval action again", |ui| ui.has("mcp-open-page"));
    assert_eq!(the_hubs(&hub), Vec::<String>::new(), "nothing is added until it's approved");
    ui.hover("mcp-open-page");
    ui.cx.executor().advance_clock(look::motion::REST);
    assert_eq!(label_of(&mut ui, "tooltip-words"), "Reopen approval at 127.0.0.1");
    ui.click("mcp-open-page");
    assert_eq!(ui.cx.opened_url(), Some(page.clone()));

    ui.click("settings-page-project-repo-2");
    ui.click("settings-page-mcp");
    assert!(!ui.has("mcp-open-page"));
    fill_in(&mut ui, "Linear", serving.server().as_str());
    ui.click("mcp-panel-go");
    let other = page_opened(&mut ui, Some(&page));
    assert_ne!(redirect_of(&other), redirect_of(&page));
    ui.click_label("More for Linear");
    ui.click_menu_item("Back to setup");
    until_stopped(&other);
    ui.click("mcp-cancel");
    let answered = back.follow();

    assert_eq!(answered.status, 200);
    assert!(answered.body.contains("Approval received"), "{}", answered.body);
    ui.wait("the server", |ui| auth_of(ui, "Linear") == Some(WORKS) && !ui.has("mcp-panel"));
    let linear = named(&ui, "Linear").unwrap();
    assert!(!ui.has(row(&linear.id)));
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    ui.wait("the row on the original project", |ui| ui.shows_label(&row(&linear.id), "Signed in"));
    assert_eq!(serving.asked_for("POST /token").len(), 1);
    until_stopped(&page);
    let code = back.query.split('&').find_map(|said| said.strip_prefix("code=")).unwrap();
    assert_eq!(files_holding(client_dir.path(), code, ""), Vec::<PathBuf>::new(), "what came back isn't kept");
    assert_eq!(hub.tool_servers().secrets_holding(code), 0, "what came back isn't kept by the hub");
}

#[gpui_kit::test]
fn a_chat_cannot_replace_another_projects_sign_in_to_add_the_same_service(cx: &mut TestAppContext) {
    let hub = project_hub();
    let other = hub.project("other");
    let workspace = crate::support::with_a_chat(&hub, &other, "ledger");
    let serving = TestHub::start_tool_server(ToolServerScript::default());
    let mut linear = crate::tool_servers::named("Linear", protocol::fixtures::tool_server_needing_sign_in("linear"));
    linear.url = serving.server();
    hub.tool_servers().add_to(&linear, &other);
    let mut ui = in_servers(cx, &hub);
    fill_in(&mut ui, "Linear", linear.url.as_str());
    ui.click("mcp-panel-go");
    let page = page_opened(&mut ui, None);

    ui.click("settings-back");
    ui.click(crate::support::sidebar_row(&workspace));
    ui.wait("the other project's server", |ui| {
        crate::tool_servers::plug_says(ui, "MCP servers, Linear needs you to sign in")
    });
    crate::tool_servers::open_card(&mut ui);
    ui.click("mcp-sign-in-linear");
    ui.wait("the separate sign-in from chat", |ui| ui.has("mcp-end-sign-in") && ui.has("mcp-reopen"));
    let other = ui.cx.opened_url().unwrap();
    assert_ne!(redirect_of(&other), redirect_of(&page));
    assert_eq!(sent_back_to(&serving, &page).follow().status, 200);
    ui.wait("the first account to be saved", |_| the_hubs(&hub).len() == 2);
    assert!(ui.has("mcp-end-sign-in"));
    ui.click("mcp-end-sign-in");
    until_stopped(&other);
    assert_eq!(hub.asked().count("tool_sign_in_start"), 2);
}

#[gpui_kit::test]
fn a_sign_in_thats_refused_says_so_and_can_be_changed_and_tried_again(cx: &mut TestAppContext) {
    let script = ToolServerScript { person: ToolServerPerson::Refuses, ..ToolServerScript::default() };
    let (hub, serving) = (project_hub(), TestHub::start_tool_server(script));
    hub.project("other");
    let mut ui = in_servers(cx, &hub);
    ui.click("mcp-add");
    ui.paste_text("https://");
    ui.press("enter");
    assert!(!ui.has("mcp-panel-go") && !ui.has("mcp-name"));
    type_in(&mut ui, "mcp-url", "Linear");
    ui.click("Linear");
    ui.click("catalog-edit");
    type_in(&mut ui, "mcp-url", "mcp.linear.app/mcp");
    ui.press("enter");
    assert_eq!(refused(&mut ui), "Couldn't sign in: an MCP server's URL starts with http:// or https://");
    type_in(&mut ui, "mcp-url", serving.server().as_str());
    ui.click("mcp-panel-go");
    let page = page_opened(&mut ui, None);

    ui.click("settings-page-project-repo-2");
    ui.click("settings-page-mcp");
    let answered = sent_back_to(&serving, &page).follow();

    assert!(answered.body.contains("Go back to Roundhouse, which says why."), "{}", answered.body);
    ui.wait_for_commands();
    assert!(!ui.has("mcp-panel") && !ui.has("mcp-refused"));
    fill_in(&mut ui, "Linear", serving.server().as_str());
    assert!(ui.on("mcp-panel-go"), "a failed draft belongs to the first project");
    ui.click("mcp-cancel");
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    ui.wait("the warning in the first project", |ui| ui.has("mcp-sign-in-details"));
    assert!(!ui.has("mcp-panel") && ui.on("mcp-add"));
    ui.click("mcp-sign-in-details");
    assert_eq!(label_of(&mut ui, "mcp-sign-in-reason"), "Couldn't sign in: the sign-in was refused");
    assert_eq!(the_hubs(&hub), Vec::<String>::new());
    until_stopped(&page);
    serving.change(|script| script.person = ToolServerPerson::Approves);
    ui.click("mcp-try-again");
    let again = page_opened(&mut ui, Some(&page));
    sent_back_to(&serving, &again).follow();
    ui.wait("the server", |ui| auth_of(ui, "Linear") == Some(WORKS) && !ui.has("mcp-panel"));
}

#[gpui_kit::test]
fn a_new_server_with_no_sign_in_says_so_in_the_panel_it_was_typed_in_and_is_added_another_way(cx: &mut TestAppContext) {
    let registered =
        TestHub::start_tool_server(ToolServerScript { client_documents: false, ..ToolServerScript::default() });
    let (hub, open) = (project_hub(), open_to_anyone());
    let only_registered = format!(
        "Roundhouse can't sign in to this server. {}, where it's signed in to, takes only apps registered with it. It \
         may take a key.",
        registered.issuer_host()
    );
    let no_sign_in = "This server has no sign-in. Anyone who can reach it can use it. To add it, choose None, or Key if \
                      it gave you one.";
    let mut ui = in_servers(cx, &hub);
    let refused_as_it_was_typed = |ui: &mut Ui<'_>, name: &str, serving: &ToolServerStandIn, why: &str| {
        fill_in(ui, name, serving.server().as_str());
        ui.click("mcp-panel-go");
        assert_eq!(refused(ui), why);
        assert_eq!(label_of(ui, "mcp-way-sign-in"), SIGN_IN_CHOSEN, "it doesn't move by itself");
        assert!(ui.on("mcp-panel-go"), "what was typed is there");
        assert_eq!(ui.cx.opened_url(), None);
        assert!(named(ui, name).is_none(), "nothing is added");
    };

    refused_as_it_was_typed(&mut ui, "Docs", &open, no_sign_in);

    choose(&mut ui, NONE_WAY);
    assert!(!ui.has("mcp-refused"));
    ui.click("mcp-panel-go");
    ui.wait("the server anyone can use", |ui| named(ui, "Docs").is_some() && !ui.has("mcp-panel"));
    let docs = named(&ui, "Docs").unwrap();
    assert_eq!((docs.url.as_str(), docs.auth), (open.server().as_str(), ToolServerAuth::Neither));

    refused_as_it_was_typed(&mut ui, "Runbooks", &registered, &only_registered);

    choose(&mut ui, KEY_WAY);
    ui.paste_text("a-made-up-key");
    registered.change(|script| script.asks = ToolServerAsks::Nothing);
    ui.press("enter");
    ui.wait("the server with a key", |ui| named(ui, "Runbooks").is_some() && !ui.has("mcp-panel"));
    let runbooks = named(&ui, "Runbooks").unwrap();
    assert_eq!(runbooks.url.as_str(), registered.server().as_str());
    assert!(matches!(runbooks.auth, ToolServerAuth::Key { .. }));
}

#[gpui_kit::test]
fn a_saved_server_without_a_sign_in_offers_edit_instead_of_retry(cx: &mut TestAppContext) {
    let registered =
        TestHub::start_tool_server(ToolServerScript { client_documents: false, ..ToolServerScript::default() });
    let open = open_to_anyone();
    let only_registered = format!(
        "Roundhouse can't sign in to this server. {}, where it's signed in to, takes only apps registered with it.",
        registered.issuer_host()
    );
    let (registered_url, open_url) = (registered.server(), open.server());
    let cases = [
        (registered_url.as_str(), only_registered.as_str()),
        (open_url.as_str(), "This server has no sign-in. Anyone who can reach it can use it."),
    ];
    for (url, why) in cases {
        let hub = project_hub();
        let linear = ToolServer {
            url: ToolServerUrl::stored(url.to_string()),
            ..protocol::fixtures::tool_server_needing_sign_in("t-1")
        };
        let id = linear.id.clone();
        hub.tool_servers().add(&linear);
        let mut ui = Ui::open_on_six(cx, &hub);
        open_settings(&mut ui);
        ui.click("settings-page-project-repo-1");
        ui.click("settings-page-mcp");
        ui.wait("the server", |ui| ui.has(more(&id)));

        ui.click(more(&id));
        ui.click_menu_item("Sign in again");
        ui.wait("the warning", |ui| ui.has("mcp-sign-in-details"));
        ui.click("mcp-sign-in-details");
        assert_eq!(label_of(&mut ui, "mcp-sign-in-reason"), why);
        assert!(!ui.has("mcp-refused") && !ui.has("mcp-way-sign-in") && !ui.has("mcp-try-again"));
        assert!(ui.on("mcp-edit"));
        ui.click("mcp-dismiss");
        assert!(!ui.has("mcp-sign-in-details"));
    }
}

#[gpui_kit::test]
fn back_to_setup_stops_the_listener_and_restores_the_form(cx: &mut TestAppContext) {
    let serving = TestHub::start_tool_server(ToolServerScript::default());
    let hub = project_hub();
    let asked = hub.asked();
    let mut ui = in_servers(cx, &hub);
    fill_in(&mut ui, "Linear", serving.server().as_str());
    ui.click("mcp-panel-go");
    page_opened(&mut ui, None);
    let redirect = asked.last("tool_sign_in_start").unwrap()["redirect"].as_str().unwrap().to_string();
    let parsed = Url::parse(&redirect).unwrap();
    let at = (parsed.host_str().unwrap().to_string(), parsed.port().unwrap());

    ui.click_label("More for Linear");
    ui.click_menu_item("Back to setup");
    assert!(ui.on("mcp-panel-go") && !ui.has("mcp-open-page"));
    ui.click("mcp-cancel");
    wait_until("the listener to stop", || std::net::TcpStream::connect(&at).is_err());
    ui.wait("the hub to be told to cancel", |_| asked.count("tool_sign_in_cancel") == 1);
    assert!(ui.on("mcp-add"));
}

/// Its tokens end sooner than the hub renews one, so the renewal check asks to renew it, and the authorization server
/// refuses.
#[gpui_kit::test]
fn a_server_that_needs_it_is_signed_in_to_again_from_its_menu_and_a_failure_is_tried_again(cx: &mut TestAppContext) {
    let (hub, serving) = (project_hub(), with_short_tokens());
    let mut ui = in_servers(cx, &hub);
    let linear = signed_in_elsewhere(&hub, &serving);
    ui.wait("the server", |ui| auth_of(ui, "Linear") == Some(WORKS));
    refuses_to_renew(&serving);
    hub.tool_servers().check_sign_ins();
    ui.wait("it to need signing in to", |ui| auth_of(ui, "Linear") == Some(NEEDS_SIGN_IN));
    assert!(ui.shows_label(&row(&linear), "Sign in again"));
    serving.change(|script| {
        (script.refreshing, script.person) = (ToolServerRefreshing::Works, ToolServerPerson::Refuses);
    });

    ui.click(more(&linear));
    ui.click_menu_item("Sign in again");

    let page = page_opened(&mut ui, None);
    sent_back_to(&serving, &page).follow();
    ui.wait("the warning", |ui| ui.has("mcp-sign-in-details"));
    ui.click("mcp-sign-in-details");
    assert_eq!(label_of(&mut ui, "mcp-sign-in-reason"), "Couldn't sign in: the sign-in was refused");
    serving.change(|script| script.person = ToolServerPerson::Approves);
    ui.click("mcp-try-again");
    let again = page_opened(&mut ui, Some(&page));
    sent_back_to(&serving, &again).follow();
    ui.wait("its sign-in to work", |ui| auth_of(ui, "Linear") == Some(WORKS) && !ui.has("mcp-panel"));
    assert_eq!(named(&ui, "Linear").unwrap().id, linear, "the same server");
    assert!(ui.shows_label(&row(&linear), "Signed in"));
}
