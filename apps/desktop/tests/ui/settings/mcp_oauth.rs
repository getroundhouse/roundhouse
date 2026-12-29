use std::net::TcpListener;

use gpui_kit::TestAppContext;
use protocol::client::mcp_oauth::registered_redirect;
use protocol::client::tool_sign_ins::REDIRECT_PORTS;
use test_hub::{TestHub, ToolServerScript, ToolServerStandIn};

use super::tool_servers::{fill_in, more, named, type_in};
use super::tool_sign_in::{page_opened, project_hub, sent_back_to, to_servers};
use crate::support::{Ui, direct_source, redirect_of};

#[gpui_kit::test]
fn a_registration_is_saved_on_approval_retained_when_unused_and_removed_on_confirmation(cx: &mut TestAppContext) {
    let hub = project_hub();
    let service = TestHub::start_tool_server(ToolServerScript {
        client_documents: false,
        challenge_scope: None,
        server_scopes: Some(vec!["read", "write"]),
        client_auth_methods: Some(vec!["client_secret_post"]),
        ..ToolServerScript::default()
    });
    let id = service.register_client(registered_redirect());
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    to_servers(&mut ui);
    assert!(!ui.has("oauth-clients"));
    fill_in(&mut ui, "Drive", service.server().as_str());
    ui.click("mcp-panel-go");
    ui.wait("the registered client prompt", |ui| ui.has("oauth-client"));
    assert!(ui.off("oauth-confirm"));
    ui.click("oauth-client");
    type_in(&mut ui, "oauth-name", "Office");
    type_in(&mut ui, "oauth-id", &id);
    type_in(&mut ui, "oauth-secret", "synthetic-secret");
    ui.click("oauth-confirm");
    ui.click("oauth-permissions");
    assert_eq!(super::git_app::label_of(&mut ui, "oauth-select"), "Clear all");
    ui.click("oauth-confirm");
    assert!(named(&ui, "Drive").is_none());
    let page = sign_in(&mut ui, None);
    assert_eq!(redirect_of(&page), registered_redirect());
    assert!(!page.contains("synthetic-secret"));
    assert_eq!(sent_back_to(&service, &page).follow().status, 200);
    ui.wait("Drive and its saved client", |ui| named(ui, "Drive").is_some() && ui.has("oauth-clients"));
    let server = named(&ui, "Drive").unwrap().id;
    ui.wait("ready to edit", |ui| ui.on("mcp-add"));
    ui.click("mcp-add");
    ui.click("Google Drive");
    assert!(ui.on("mcp-panel-go"), "another Drive account starts with a free name");
    let url = ui.bounds("mcp-url");
    ui.press("secondary-right");
    ui.press("backspace");
    assert!(ui.has("mcp-conflict") && ui.off("mcp-panel-go"));
    assert_eq!(ui.bounds("mcp-url"), url, "a short correction leaves the form in place");
    type_in(&mut ui, "mcp-name", "Drive Personal");
    assert!(!ui.has("mcp-conflict") && ui.on("mcp-panel-go"));
    ui.click("mcp-cancel");
    ui.click(more(&server));
    ui.click_menu_item("Edit…");
    ui.click("oauth-settings");
    ui.wait("the current registration and permissions", |ui| ui.has("oauth-client") && ui.on("oauth-confirm"));
    ui.click("oauth-back");
    ui.click("mcp-cancel");
    share(&mut ui, &service, &page);
    rotate(&mut ui, &hub);

    ui.click(more(&named(&ui, "Gmail").unwrap().id));
    ui.click_menu_item("Remove…");
    ui.click("remove-mcp-server-act");
    ui.wait("no servers", |ui| ui.has("mcp-none-added"));
    remove_unused(&mut ui);
}

fn sign_in(ui: &mut Ui<'_>, before: Option<&str>) -> String {
    ui.wait("the callback port to be free", |_| TcpListener::bind(("127.0.0.1", REDIRECT_PORTS[0])).is_ok());
    ui.click("oauth-confirm");
    ui.wait("the sign-in page", |ui| ui.has("mcp-open-page") || ui.has("oauth-problem"));
    assert!(!ui.has("oauth-problem"), "{}", super::git_app::label_of(ui, "oauth-problem"));
    page_opened(ui, before)
}

fn share(ui: &mut Ui<'_>, service: &ToolServerStandIn, before: &str) {
    fill_in(ui, "Gmail", service.server().as_str());
    ui.click("mcp-panel-go");
    ui.wait("review before using the only matching client", |ui| ui.has("oauth-client"));
    assert!(ui.on("oauth-confirm"), "the matching client and all permissions are selected");
    ui.click("oauth-permissions");
    ui.click("oauth-scope-1");
    ui.click("oauth-confirm");
    let page = sign_in(ui, Some(before));
    assert!(page.contains("scope=read&") || page.ends_with("scope=read"));
    ui.click_label("More for Gmail");
    ui.click_menu_item("Back to setup");
    ui.wait("the approved choices after cancelling", |ui| ui.has("oauth-client") && ui.on("oauth-confirm"));
    let mut busy = None;
    ui.wait("the previous callback listener to release its port", |_| {
        busy = TcpListener::bind(("127.0.0.1", REDIRECT_PORTS[0])).ok();
        busy.is_some()
    });
    ui.click("oauth-confirm");
    ui.wait("why it can’t continue", |ui| ui.has("oauth-problem"));
    assert!(super::git_app::label_of(ui, "oauth-problem").contains("Port 17867 is busy"));
    drop(busy);
    let next = sign_in(ui, Some(&page));
    assert_eq!(sent_back_to(service, &next).follow().status, 200);
    ui.wait("the second server", |ui| named(ui, "Gmail").is_some() && ui.on("mcp-add"));
}

fn rotate(ui: &mut Ui<'_>, hub: &TestHub) {
    ui.click("oauth-clients");
    ui.wait("the current provider list", |ui| ui.has("oauth-provider-0"));
    ui.click("oauth-provider-0");
    ui.click("oauth-edit-0");
    assert!(ui.off("oauth-remove"));
    type_in(ui, "oauth-name", &"a".repeat(201));
    ui.click("oauth-confirm");
    ui.wait("the reason the name was refused", |ui| ui.has("oauth-problem"));
    assert!(super::git_app::label_of(ui, "oauth-problem").contains("client name"));
    assert!(ui.has("oauth-name"));

    ui.click("oauth-replace");
    type_in(ui, "oauth-replacement", "second-secret");
    hub.tool_servers().remove(&named(ui, "Drive").unwrap().id);
    ui.click("oauth-confirm");
    ui.wait("confirmation with the new server count", |ui| ui.has("oauth-problem"));
    assert!(super::git_app::label_of(ui, "oauth-problem").contains("Confirm the replacement again"));
    assert_eq!(hub.tool_servers().secrets_holding("second-secret"), 0);
    assert!(ui.on("oauth-confirm"));

    ui.click("oauth-confirm");
    ui.wait("the client list again", |ui| ui.has("oauth-edit-0"));
    assert_eq!(hub.tool_servers().secrets_holding("second-secret"), 1);
    ui.click("oauth-close");
}

fn remove_unused(ui: &mut Ui<'_>) {
    ui.click("oauth-clients");
    ui.wait("the current provider list", |ui| ui.has("oauth-provider-0"));
    ui.click("oauth-provider-0");
    ui.click("oauth-edit-0");
    ui.click("oauth-remove");
    ui.click("oauth-confirm");
    ui.wait("no more clients", |ui| !ui.has("oauth-clients"));
}

#[gpui_kit::test]
fn search_and_custom_scopes_stay_in_the_server_draft_until_approval(cx: &mut TestAppContext) {
    let hub = project_hub();
    let service = TestHub::start_tool_server(ToolServerScript {
        challenge_scope: Some("required"),
        server_scopes: Some(vec!["required", "users:read", "users:read.email", "list", "find", "write"]),
        ..ToolServerScript::default()
    });
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    to_servers(&mut ui);
    fill_in(&mut ui, "Reports", service.server().as_str());
    ui.click("oauth-settings");
    ui.wait("the automatic client", |ui| ui.has("oauth-client"));
    ui.click("oauth-permissions");
    type_in(&mut ui, "oauth-search", "users:read");
    assert!(ui.has("oauth-scope-1") && !ui.has("oauth-scope-2"));
    ui.click("oauth-select");
    ui.click("oauth-select");
    ui.click("oauth-add-scope");
    type_in(&mut ui, "oauth-scope", "one two");
    ui.click("oauth-confirm");
    ui.click("oauth-confirm");
    ui.click("oauth-permissions");
    type_in(&mut ui, "oauth-search", "two");
    assert!(ui.has("oauth-scope-0"));
    ui.click("oauth-cancel");
    ui.click("oauth-back");
    ui.click("mcp-cancel");
    assert!(!ui.has("oauth-clients"));
    assert!(service.asked_for("POST /token").is_empty());
}

#[gpui_kit::test]
fn the_catalog_waits_for_a_click_and_back_restores_the_search(cx: &mut TestAppContext) {
    let hub = project_hub();
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    to_servers(&mut ui);
    ui.click("mcp-add");
    assert!(ui.has("Google Drive") && ui.has("Figma") && !ui.has("mcp-panel-go"));
    ui.paste_text("drive");
    assert!(ui.has("Google Drive") && !ui.has("Figma"));
    ui.click("Google Drive");
    assert!(ui.on("oauth-settings") && ui.on("mcp-panel-go"));
    ui.click("catalog-back");
    assert!(ui.has("Google Drive") && !ui.has("Figma"));
    type_in(&mut ui, "mcp-url", "https://drivemcp.googleapis.com/mcp/v1");
    ui.press("enter");
    assert!(ui.has("Google Drive") && !ui.has("mcp-name"));
    ui.click("Google Drive");
    ui.click("catalog-edit");
    assert!(ui.has("mcp-name") && ui.has("mcp-way-key"));
    ui.click("mcp-cancel");
    ui.click("mcp-add");
    ui.paste_text("https://drivemcp.googleapis.com/mcp/v1?account=second");
    assert!(ui.has("mcp-name") && !ui.has("Google Drive"));
    type_in(&mut ui, "mcp-name", "Drive");
    ui.click("mcp-way-key");
    ui.paste_text("synthetic-key");
    type_in(&mut ui, "mcp-url", "https:///mcp/v1?account=second");
    assert!(!ui.has("mcp-panel-go"));
    type_in(&mut ui, "mcp-url", "https://drivemcp.googleapis.com/mcp/v1?account=second");
    assert!(ui.has("mcp-key") && ui.on("mcp-panel-go"), "the name and key survived the correction");
    type_in(&mut ui, "mcp-url", "drive");
    assert!(!ui.has("mcp-key") && !ui.has("mcp-panel-go"));
    ui.click("Google Drive");
    assert!(ui.on("mcp-panel-go") && !ui.has("mcp-key"));
    assert!(ui.cx.opened_url().is_none());
}

#[gpui_kit::test]
fn automatic_sign_in_asks_for_all_server_scopes_and_keeps_edits_after_a_refusal(cx: &mut TestAppContext) {
    let hub = project_hub();
    let service = TestHub::start_tool_server(ToolServerScript {
        challenge_scope: Some("read"),
        server_scopes: Some(vec!["read", "write"]),
        authorization_scopes: Some(vec!["read", "write", "unrelated"]),
        ..ToolServerScript::default()
    });
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    to_servers(&mut ui);
    fill_in(&mut ui, "Reports", service.server().as_str());
    ui.click("mcp-panel-go");
    let page = page_opened(&mut ui, None);
    assert!(page.contains("scope=read+write") && !page.contains("unrelated"));
    assert!(!ui.labelled("More for Reports").is_empty());
    let mut response = sent_back_to(&service, &page);
    response.query.push_str("&error=invalid_scope&error_description=private");
    assert!(!response.follow().body.contains("Approval received"));
    ui.wait("the warning on the draft", |ui| ui.has("mcp-sign-in-details"));
    assert!(!ui.has("oauth-client") && ui.on("mcp-add"));
    ui.click("mcp-sign-in-details");
    let why = super::git_app::label_of(&mut ui, "mcp-sign-in-reason");
    assert!(why.contains("Edit Reports permissions") && !why.contains("private"), "{why}");
    assert!(service.asked_for("POST /token").is_empty());
    ui.click("mcp-edit-permissions");
    assert!(!ui.has("oauth-problem"));
    ui.click("oauth-scope-1");
    ui.click("oauth-confirm");
    ui.click("oauth-back");
    ui.click("mcp-panel-go");
    let retry = page_opened(&mut ui, Some(&page));
    assert!(retry.contains("scope=read") && !retry.contains("write"));
    assert!(sent_back_to(&service, &retry).follow().body.contains("Approval received"));
    ui.wait("the Reports server menu button", |ui| {
        ui.on("mcp-add")
            && !ui.has("mcp-open-page")
            && named(ui, "Reports").is_some_and(|server| ui.has(more(&server.id)))
    });
    ui.click(more(&named(&ui, "Reports").unwrap().id));
    ui.click_menu_item("Sign in again");
    let again = page_opened(&mut ui, Some(&retry));
    assert!(again.contains("scope=read") && !again.contains("write"));
    ui.click(more(&named(&ui, "Reports").unwrap().id));
    ui.click_menu_item("Cancel sign-in");
}

#[gpui_kit::test]
fn a_saved_login_with_rejected_permissions_opens_review_instead_of_repeating_the_request(cx: &mut TestAppContext) {
    let hub = project_hub();
    let service = TestHub::start_tool_server(ToolServerScript {
        challenge_scope: Some("read"),
        server_scopes: Some(vec!["read", "write"]),
        ..ToolServerScript::default()
    });
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    to_servers(&mut ui);
    fill_in(&mut ui, "Reports", service.server().as_str());
    ui.click("mcp-panel-go");
    let first = page_opened(&mut ui, None);
    ui.tab_to(&"mcp-open-page".into());
    assert_eq!(super::git_app::label_of(&mut ui, "tooltip-words"), "Reopen approval at 127.0.0.1");
    ui.press("escape");
    assert!(ui.has("mcp-open-page") && !ui.has("tooltip-words"));
    assert_eq!(ui.labelled("Waiting for approval. Reopen approval at 127.0.0.1")[0].focused(), Some(true));
    ui.press("enter");
    assert_eq!(ui.cx.opened_url(), Some(first.clone()));
    sent_back_to(&service, &first).follow();
    ui.wait("saved", |ui| named(ui, "Reports").is_some() && ui.on("mcp-add"));
    ui.click(more(&named(&ui, "Reports").unwrap().id));
    ui.click_menu_item("Sign in again");
    let page = page_opened(&mut ui, Some(&first));
    let mut response = sent_back_to(&service, &page);
    response.query.push_str("&error=invalid_scope");
    response.follow();
    ui.wait("the warning", |ui| ui.has("mcp-sign-in-details"));
    ui.click("mcp-sign-in-details");
    ui.click("mcp-review");
    ui.wait("the saved permissions", |ui| ui.has("oauth-permissions"));
    assert_eq!(ui.cx.opened_url(), Some(page));
}

#[gpui_kit::test]
fn two_projects_can_approve_the_same_service_in_reverse_order(cx: &mut TestAppContext) {
    let hub = project_hub();
    hub.project("second");
    let service = TestHub::start_tool_server(ToolServerScript::default());
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    to_servers(&mut ui);
    fill_in(&mut ui, "Work", service.server().as_str());
    ui.click("mcp-panel-go");
    let first = page_opened(&mut ui, None);
    ui.click("settings-page-project-repo-2");
    ui.click("settings-page-mcp");
    fill_in(&mut ui, "Personal", service.server().as_str());
    ui.click("mcp-panel-go");
    let second = page_opened(&mut ui, Some(&first));
    assert_ne!(redirect_of(&first), redirect_of(&second));
    sent_back_to(&service, &second).follow();
    ui.wait("the second project to have its login", |ui| {
        named(ui, "Personal").is_some_and(|s| ui.on(more(&s.id))) && ui.on("mcp-add")
    });
    assert!(named(&ui, "Work").is_none());
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    assert!(ui.has("mcp-open-page"));
    sent_back_to(&service, &first).follow();
    ui.wait("the first project to have its login", |ui| {
        named(ui, "Work").is_some_and(|s| ui.on(more(&s.id))) && ui.on("mcp-add")
    });
}
