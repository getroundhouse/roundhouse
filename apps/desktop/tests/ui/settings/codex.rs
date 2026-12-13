#![cfg(test)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::TestAppContext;
use protocol::client::account_sign_ins::{AccountSignInBegun, AccountSignInEnded, AccountSignInPage};
use protocol::client::tool_sign_ins::redirect;
use protocol::client::{ClientRequest, ClientResponse};
use protocol::model::{Account, AgentKind, HeldLogin};
use test_hub::{NOW_MS, TestHub};

use super::made_up::in_agents_of;
use crate::support::{SentBack, Ui, redirect_of};

const GO: &str = "continue-chatgpt";
const OPEN: &str = "https://auth.openai.com/api/accounts/authorize";

fn hub() -> TestHub {
    TestHub::builder().agents(agents::descriptions()).build()
}

fn choose(ui: &mut Ui<'_>) {
    ui.click("accounts-connect");
    ui.click_menu_item("Codex");
    ui.wait("the ChatGPT panel", |ui| ui.on(GO));
    assert!(!ui.has("accounts-token"));
}

fn start(ui: &mut Ui<'_>) -> String {
    let before = ui.cx.opened_url();
    ui.click(GO);
    ui.wait("the browser", |ui| ui.cx.opened_url() != before && !ui.has(GO));
    redirect_of(&ui.cx.opened_url().unwrap())
}

fn account() -> Account {
    Account {
        name: Some("ada@example.invalid".into()),
        login_agent: Some(AgentKind::Codex),
        held_login: Some(HeldLogin { connected_at_ms: NOW_MS, ends_at_ms: None }),
        ..protocol::fixtures::account("codex-login-test")
    }
}

fn begins(hub: &TestHub) {
    hub.wire().respond(
        |r| matches!(r, ClientRequest::AccountSignInStart(_)),
        |request| {
            let ClientRequest::AccountSignInStart(asked) = request else { unreachable!() };
            let page = AccountSignInPage::new(format!("{OPEN}?state=made-up&redirect_uri={}", redirect(asked.port)));
            Ok(ClientResponse::AccountSignInBegun(AccountSignInBegun { page }))
        },
    );
}

#[gpui_kit::test]
fn declining_plan_access_then_granting_it_shows_the_account_and_opens_usage(cx: &mut TestAppContext) {
    let hub = hub();
    begins(&hub);
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    // The reply creates an account after the initial list, so its revision has to be newer.
    let listed = hub.connect("test").unwrap().records().unwrap().rev;
    let connected = Account { rev: protocol::model::Rev::new(listed.get() + 1), ..account() };
    hub.wire().respond(
        |r| matches!(r, ClientRequest::AccountSignInFinish(_)),
        move |request| {
            let ClientRequest::AccountSignInFinish(asked) = request else { unreachable!() };
            assert_eq!(asked.returned.as_str(), "code=returned&state=made-up");
            let result = if count.fetch_add(1, Ordering::SeqCst) == 0 {
                AccountSignInEnded::Declined
            } else {
                AccountSignInEnded::Connected { account: connected.clone() }
            };
            Ok(ClientResponse::AccountSignInEnded(result))
        },
    );
    let (hub, mut ui) = in_agents_of(cx, hub);
    choose(&mut ui);
    let to = start(&mut ui);
    let first = hub.asked().last("account_sign_in_start").unwrap();
    assert_eq!(SentBack { to: to.clone(), query: "code=stray&state=other".into() }.follow().status, 400);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let query = "code=returned&state=made-up".to_string();
    assert_eq!(SentBack { to, query: query.clone() }.follow().status, 200);
    ui.wait("the request to allow plan use", |ui| ui.has("plan-refused") && ui.on(GO));
    assert!(!ui.has("account-codex-login-test"));
    let to = start(&mut ui);
    let next = hub.asked().last("account_sign_in_start").unwrap();
    assert_eq!(first["id"], next["id"]);
    assert_eq!(SentBack { to, query }.follow().status, 200);
    ui.wait("the new account and confirmation", |ui| ui.on("got-it") && ui.has("account-codex-login-test"));
    ui.click("manage-plan");
    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://chatgpt.com/settings/usage"));
    ui.click("got-it");
    assert!(!ui.has("accounts-panel"));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[gpui_kit::test]
fn renewing_uses_the_same_account_and_cancel_puts_away_the_listener(cx: &mut TestAppContext) {
    let hub = hub();
    hub.accounts().add(&account());
    begins(&hub);
    let (hub, mut ui) = in_agents_of(cx, hub);
    ui.click("account-more-codex-login-test");
    ui.click_menu_item("Renew");
    ui.wait("the sign-in", |ui| ui.on(GO));
    let _ = start(&mut ui);
    ui.click("cancel");
    ui.wait("the panel to close", |ui| !ui.has("accounts-panel"));
    let asked = hub.asked();
    ui.wait("the hub to hear of the cancellation", |_| asked.count("account_sign_in_cancel") == 1);
    let start = asked.last("account_sign_in_start").unwrap();
    assert_eq!(start["account"], "codex-login-test");
    assert_eq!(asked.last("account_sign_in_cancel").unwrap()["id"], start["id"]);
    assert_eq!(asked.count("account_sign_in_finish"), 0);
    assert!(ui.has("account-codex-login-test"));
}

#[gpui_kit::test]
fn the_browser_never_opens_a_sign_in_for_another_site(cx: &mut TestAppContext) {
    let hub = hub();
    hub.wire().respond(
        |r| matches!(r, ClientRequest::AccountSignInStart(_)),
        |request| {
            let ClientRequest::AccountSignInStart(start) = request else { unreachable!() };
            let page = AccountSignInPage::new(format!(
                "https://example.invalid/api/accounts/authorize?state=s&redirect_uri={}",
                redirect(start.port)
            ));
            Ok(ClientResponse::AccountSignInBegun(AccountSignInBegun { page }))
        },
    );
    let (_hub, mut ui) = in_agents_of(cx, hub);
    choose(&mut ui);
    ui.click(GO);
    ui.wait("a refusal", |ui| ui.has("plan-refused"));
    assert!(ui.cx.opened_url().is_none());
}
