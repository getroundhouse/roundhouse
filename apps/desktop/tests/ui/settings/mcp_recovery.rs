use gpui_kit::TestAppContext;
use test_hub::{TestHub, ToolServerScript};

use super::git_app::label_of;
use super::tool_servers::{fill_in, more, named};
use super::tool_sign_in::{page_opened, project_hub, sent_back_to, to_servers};
use crate::support::{Ui, direct_source};

fn expire_approvals(ui: &mut Ui<'_>) {
    ui.cx.update(|cx| {
        cx.set_global(desktop::Timers {
            tool_sign_in_sends_back: std::time::Duration::from_millis(100),
            ..desktop::Timers::DEFAULT
        });
    });
}

#[gpui_kit::test]
fn a_timed_out_add_can_retry_from_the_row_with_the_selected_permissions(cx: &mut TestAppContext) {
    let hub = project_hub();
    let service = TestHub::start_tool_server(ToolServerScript {
        challenge_scope: Some("read"),
        server_scopes: Some(vec!["read", "write"]),
        ..ToolServerScript::default()
    });
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    to_servers(&mut ui);
    expire_approvals(&mut ui);
    fill_in(&mut ui, "Reports", service.server().as_str());
    ui.click("mcp-panel-go");
    ui.wait("the expired draft", |ui| ui.has("mcp-try-again"));
    let first = ui.cx.opened_url().unwrap();
    assert!(!ui.has("oauth-client") && !ui.has("mcp-panel") && ui.on("mcp-add"));
    assert!(named(&ui, "Reports").is_none());
    ui.cx.update(|cx| cx.set_global(desktop::Timers::DEFAULT));
    ui.click("mcp-try-again");
    let next = page_opened(&mut ui, Some(&first));
    assert!(next.contains("scope=read+write"));
    sent_back_to(&service, &next).follow();
    ui.wait("the server to be added", |ui| named(ui, "Reports").is_some() && ui.on("mcp-add"));
}

#[gpui_kit::test]
fn an_expired_approval_leaves_working_access_alone_and_offers_a_new_request_when_needed(cx: &mut TestAppContext) {
    use super::tool_sign_in::{
        NEEDS_SIGN_IN, WORKS, auth_of, in_servers, refuses_to_renew, signed_in_elsewhere, with_short_tokens,
    };
    let hub = project_hub();
    let service = with_short_tokens();
    let id = signed_in_elsewhere(&hub, &service);
    let mut ui = in_servers(cx, &hub);
    expire_approvals(&mut ui);
    ui.click(more(&id));
    ui.click_menu_item("Sign in again");
    ui.wait("the warning beside Signed in", |ui| ui.has("mcp-sign-in-details"));
    assert_eq!(label_of(&mut ui, "mcp-auth-status"), "Signed in");
    ui.tab_to(&"mcp-sign-in-details".into());
    ui.press("enter");
    assert_eq!(label_of(&mut ui, "mcp-sign-in-reason"), "Linear is still using the previous account.");
    ui.click("mcp-dismiss");
    assert_eq!(auth_of(&ui, "Linear"), Some(WORKS));
    refuses_to_renew(&service);
    hub.tool_servers().check_sign_ins();
    ui.wait("the saved login to expire", |ui| auth_of(ui, "Linear") == Some(NEEDS_SIGN_IN));
    ui.click(more(&id));
    ui.click_menu_item("Sign in again");
    ui.wait("the timeout action", |ui| ui.has("mcp-try-again"));
    let previous = ui.cx.opened_url().unwrap();
    ui.cx.update(|cx| cx.set_global(desktop::Timers::DEFAULT));
    ui.tab_to(&"mcp-try-again".into());
    ui.press("enter");
    let next = page_opened(&mut ui, Some(&previous));
    sent_back_to(&service, &next).follow();
    ui.wait("a new approval", |ui| auth_of(ui, "Linear") == Some(WORKS) && ui.on("mcp-add"));
}

#[gpui_kit::test]
fn cancelling_a_check_keeps_its_late_reply_out_of_the_next_form(cx: &mut TestAppContext) {
    let hub = project_hub();
    let service = TestHub::start_tool_server(ToolServerScript::default());
    let held = hub.wire().hold_seven_requests("McpOAuth.begin");
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    to_servers(&mut ui);
    fill_in(&mut ui, "Reports", service.server().as_str());
    ui.click("mcp-panel-go");
    ui.wait("the hub to receive the sign-in", |_| held.held() == 1);
    assert_eq!(label_of(&mut ui, "mcp-panel-go"), "Checking…");
    assert!(ui.off("mcp-panel-go") && ui.on("mcp-cancel") && ui.has("mcp-none-added"));
    ui.click("mcp-cancel");
    fill_in(&mut ui, "Another", service.server().as_str());
    held.let_go();
    ui.wait_for_commands();
    assert!(ui.on("mcp-panel-go") && !ui.has("mcp-refused"));
    assert!(ui.has("mcp-none-added") && ui.cx.opened_url().is_none());
}

#[gpui_kit::test]
fn closing_a_warning_keeps_the_draft_and_discarding_it_leaves_the_other_one_alone(cx: &mut TestAppContext) {
    let hub = project_hub();
    let service = TestHub::start_tool_server(ToolServerScript::default());
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    to_servers(&mut ui);
    let mut last = None;
    for name in ["Work", "Personal"] {
        fill_in(&mut ui, name, service.server().as_str());
        ui.click("mcp-panel-go");
        let page = page_opened(&mut ui, last.as_deref());
        let mut response = sent_back_to(&service, &page);
        response.query.push_str("&error=access_denied");
        response.follow();
        ui.wait("the failed request to end", |ui| ui.on("mcp-add"));
        last = Some(page);
        if name == "Work" {
            ui.click("mcp-sign-in-details");
            assert_eq!(label_of(&mut ui, "mcp-dismiss"), "Close");
            ui.click("mcp-dismiss");
            assert!(ui.has("mcp-sign-in-details") && !ui.has("mcp-sign-in-reason"));
        }
    }
    assert_eq!(ui.labelled("Sign-in failed").len(), 2);
    assert_eq!(ui.labelled("Draft").len(), 2);
    ui.click_label("More for Work");
    ui.click_menu_item("Discard setup");
    assert_eq!(ui.labelled("Sign-in failed").len(), 1);
    assert_eq!(ui.labelled("Draft").len(), 1);
    ui.click_label("More for Personal");
    ui.click_menu_item("Back to setup");
    assert!(ui.on("oauth-confirm") && !ui.has("oauth-problem"));
    ui.click("oauth-back");
    assert!(ui.texts_shown().contains("Personal") && !ui.has("mcp-refused"));
    ui.click("mcp-cancel");
    assert!(ui.has("mcp-none-added"));
}

#[gpui_kit::test]
fn discarding_a_timed_out_edit_keeps_the_working_connection(cx: &mut TestAppContext) {
    use super::tool_sign_in::{WORKS, auth_of, in_servers, signed_in_elsewhere};
    let hub = project_hub();
    let service = TestHub::start_tool_server(ToolServerScript::default());
    let moved = TestHub::start_tool_server(ToolServerScript::default());
    let id = signed_in_elsewhere(&hub, &service);
    let mut ui = in_servers(cx, &hub);
    expire_approvals(&mut ui);
    super::tool_server_edit::edit(&mut ui, &id);
    super::tool_servers::type_in(&mut ui, "mcp-url", moved.server().as_str());
    ui.click("mcp-panel-go");
    ui.wait("the expired edit", |ui| ui.has("mcp-sign-in-details"));
    assert_eq!(label_of(&mut ui, "mcp-auth-status"), "Signed in");
    ui.click("mcp-sign-in-details");
    assert_eq!(label_of(&mut ui, "mcp-sign-in-reason"), "Sign-in timed out. Linear still uses its previous settings.");
    assert_eq!(label_of(&mut ui, "mcp-dismiss"), "Discard changes");
    ui.click("mcp-dismiss");
    assert!(!ui.has("mcp-sign-in-details") && !ui.has("mcp-panel"));
    assert_eq!(named(&ui, "Linear").unwrap().url.as_str(), service.server().as_str());
    assert_eq!(auth_of(&ui, "Linear"), Some(WORKS));
}
