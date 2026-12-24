#![cfg(test)]

use std::path::PathBuf;

use gpui_kit::{SharedString, TestAppContext};
use protocol::model::{GithubAccount, GithubAccountId, GithubToken, SentCredential};
use test_hub::{GithubAnswer, GithubScript, TestHub};

use super::open_settings;
use crate::support::{Ui, direct_source, files_holding};

const TOKEN: &str = "github_pat_made_up_for_a_test";
const ANOTHER: &str = "github_pat_another_made_up";

fn knowing_two() -> GithubScript {
    GithubScript {
        users: vec![(TOKEN, GithubAnswer::user(7, "ada", None)), (ANOTHER, GithubAnswer::user(8, "grace", None))],
        ..GithubScript::default()
    }
}

/// Opens the app on the Git page of Settings, once the hub's settings have said it keeps GitHub accounts, so Connect
/// account is on.
pub(super) fn in_git<'a>(cx: &'a mut TestAppContext, hub: &TestHub) -> Ui<'a> {
    let mut ui = Ui::open_on(cx, hub);
    to_git(&mut ui);
    ui
}

fn to_git(ui: &mut Ui<'_>) {
    open_settings(ui);
    ui.click("settings-page-git");
    ui.wait("Connect account to be on", |ui| ui.on("git-connect"));
}

pub(super) fn default(ui: &Ui<'_>) -> Option<GithubAccountId> {
    ui.view().records().hub_settings()?.github.as_ref()?.account.clone()
}

/// What workers are sent for the default, once the hub's settings say it for the default they name.
fn sent(ui: &Ui<'_>) -> Option<SentCredential> {
    ui.view().records().hub_settings()?.github.as_ref()?.sent_for_default().cloned()
}

/// The default account as the hub says when asked, rather than as the app shows it.
fn the_hubs_default(hub: &TestHub) -> Option<GithubAccountId> {
    hub.connect("test").unwrap().records().unwrap().hub_settings.unwrap().github.unwrap().account
}

fn the_hubs(hub: &TestHub) -> Vec<GithubAccount> {
    hub.connect("test").unwrap().records().unwrap().github_accounts
}

fn connected(hub: &TestHub, token: &str) -> GithubAccountId {
    hub.connect("test").unwrap().github_account_connect(GithubToken::new(token), None).unwrap().id
}

pub(super) fn more(account: &GithubAccountId) -> SharedString {
    format!("git-more-{account}").into()
}

#[gpui_kit::test]
fn a_token_connected_here_becomes_the_default_only_the_hub_keeps_it_and_one_github_refuses_says_why(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::builder().github_script(knowing_two()).build();
    let (client_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source);
    to_git(&mut ui);
    assert!(ui.has("git-none-added"));

    ui.click("git-connect");
    ui.click("git-use-token");
    assert!(ui.off("git-panel-connect"), "until there's a token");
    ui.paste_text("github_pat_github_never_made");
    ui.press("enter");
    ui.wait("GitHub's refusal", |ui| ui.has("git-refused"));
    assert!(ui.has("git-panel"), "a token GitHub refuses: it stays open, to paste another");
    assert!(ui.off("git-panel-connect"), "a token GitHub refuses: its field is empty");
    assert!(ui.view().records().github_accounts().is_empty(), "a token GitHub refuses: nothing was connected");
    assert!(the_hubs(&hub).is_empty(), "a token GitHub refuses: the hub has nothing either");

    ui.paste_text(TOKEN);
    ui.click("git-panel-connect");

    ui.wait("the account", |ui| !ui.view().records().github_accounts().is_empty() && !ui.has("git-panel"));
    let account = ui.view().records().github_accounts()[0].clone();
    // What GitHub calls its user comes apart from its record, once the hub has asked.
    ui.wait("its username", |ui| ui.view().records().github_username(&account).to_string() == "ada");
    // Which account is the default, and what workers are sent for it, are on the hub's settings record, which reaches
    // the app apart from the account's. Until the hub has heard who GitHub says the user is, what's sent is a block,
    // and the settings can say so after the username has reached the app, so it's what's sent that's waited for.
    let its_login = SentCredential::Account { account: account.id.clone() };
    ui.wait("the first account's login to be what workers are sent", |ui| sent(ui).as_ref() == Some(&its_login));
    assert_eq!(default(&ui), Some(account.id.clone()), "it's the default");
    assert!(ui.has(more(&account.id)), "it's listed, with its menu");
    assert!(!ui.has("git-none-added"));
    assert!(!ui.has("git-blocked"));
    assert_eq!(files_holding(client_dir.path(), TOKEN, ""), Vec::<PathBuf>::new(), "nothing else has it");
    assert_eq!(hub.github().secrets_holding(TOKEN), 1, "the hub's GitHub logins do");
}

#[gpui_kit::test]
fn disconnecting_asks_first_and_removes_the_account_leaving_no_default_until_one_is_chosen(cx: &mut TestAppContext) {
    let hub = TestHub::builder().github_script(knowing_two()).build();
    let ada = connected(&hub, TOKEN);
    let grace = connected(&hub, ANOTHER);
    let mut ui = in_git(cx, &hub);
    ui.wait("their rows", |ui| ui.has(more(&ada)) && ui.has(more(&grace)));

    ui.click(more(&ada));
    ui.click_menu_item("Disconnect");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("disconnect-github-account-keep");
    ui.wait_for_commands();
    assert_eq!(the_hubs(&hub).len(), 2, "nothing is forgotten without asking");

    ui.click(more(&ada));
    ui.click_menu_item("Disconnect");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("disconnect-github-account-act");

    ui.wait("ada's row gone, and no default", |ui| !ui.has(more(&ada)) && ui.has("git-blocked"));
    let ids = the_hubs(&hub).into_iter().map(|account| account.id).collect::<Vec<_>>();
    assert_eq!(ids, std::slice::from_ref(&grace), "only grace is left");
    assert_eq!((the_hubs_default(&hub), default(&ui)), (None, None), "a disconnected default leaves none");
    assert_eq!(hub.github().secrets_holding(TOKEN), 0, "the hub forgot the token");

    ui.pick_item("git-default", "grace, Token");
    ui.wait("grace the default", |ui| default(ui) == Some(grace.clone()) && !ui.has("git-blocked"));
}

/// Another token of ada's, which GitHub knows as hers.
const ADAS_NEXT: &str = "github_pat_ada_made_up_next";

#[gpui_kit::test]
fn renew_from_an_accounts_menu_puts_the_token_in_place_of_the_accounts_old_one(cx: &mut TestAppContext) {
    let ada = GithubAnswer::user(7, "ada", None);
    let script = GithubScript { users: vec![(TOKEN, ada.clone()), (ADAS_NEXT, ada)], ..GithubScript::default() };
    let hub = TestHub::builder().github_script(script).build();
    let account = connected(&hub, TOKEN);
    let mut ui = in_git(cx, &hub);
    ui.wait("its row", |ui| ui.has(more(&account)));

    ui.click(more(&account));
    ui.click_menu_item("Renew");
    ui.paste_text(ADAS_NEXT);
    ui.press("enter");
    ui.wait("the new login", |ui| !ui.has("git-panel"));
    let ids = |accounts: Vec<GithubAccount>| accounts.into_iter().map(|account| account.id).collect::<Vec<_>>();
    let renewed = (ids(the_hubs(&hub)), hub.github().secrets_holding(TOKEN));
    assert_eq!(renewed, (vec![account.clone()], 0), "renewed in place, and the token it had is forgotten");
    assert!(the_hubs(&hub)[0].held_login.is_some());
    assert_eq!(the_hubs_default(&hub), Some(account));
    assert_eq!(hub.github().secrets_holding(ADAS_NEXT), 1);
}

#[gpui_kit::test]
fn the_default_is_chosen_from_the_account_picker(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let ada = protocol::fixtures::github_account("gh-ada");
    let mut grace = protocol::fixtures::github_account("gh-grace");
    grace.user = protocol::fixtures::github_user(8);
    hub.github().add_account(&ada);
    hub.github().add_account(&grace);
    hub.observe(protocol::fixtures::observed::username(ada.id.clone(), "ada"));
    hub.observe(protocol::fixtures::observed::username(grace.id.clone(), "grace"));
    hub.github().set_default(&ada.id);
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-git");
    ui.wait("their rows", |ui| ui.has(more(&grace.id)));
    assert_eq!(default(&ui), Some(ada.id));

    ui.pick_item("git-default", "grace, Token");

    ui.wait("the hub to be told grace is the default", |_| {
        asked.last("github_account_set_default").and_then(|v| v.get("account")?.as_str().map(str::to_string))
            == Some(grace.id.to_string())
    });
    ui.wait("grace the default", |ui| default(ui) == Some(grace.id.clone()));
}

#[gpui_kit::test]
fn changing_the_default_keeps_running_workspaces_on_their_accounts_until_apply_now(cx: &mut TestAppContext) {
    use protocol::client::github_accounts::GithubLoginPreview;
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    hub.prepare_preview_providers(&project);
    let ada = protocol::fixtures::github_account("gh-ada");
    let mut grace = protocol::fixtures::github_account("gh-grace");
    grace.user = protocol::fixtures::github_user(8);
    hub.github().add_account(&ada);
    hub.github().add_account(&grace);
    hub.observe(protocol::fixtures::observed::username(ada.id.clone(), "ada"));
    hub.observe(protocol::fixtures::observed::username(grace.id.clone(), "grace"));
    hub.github().set_default(&ada.id);
    let client = hub.connector_with_seven()(&"test".into()).unwrap();
    let workspace = test_hub::create_workspace(&client, &project).unwrap();
    let mut ui = in_git(cx, &hub);
    ui.pick_item("git-default", "grace, Token");
    ui.wait("grace the default", |ui| default(ui) == Some(grace.id.clone()));
    ui.wait("the inline action", |ui| ui.on("apply-github-now"));
    assert!(ui.on("git-default"));
    let preview = || client.call(GithubLoginPreview::Account { account: grace.id.clone() }).unwrap().workspaces;
    assert_eq!(preview(), std::slice::from_ref(&workspace.id));
    hub.github().set_default(&ada.id);
    ui.wait("a different default to retire the action", |ui| {
        default(ui) == Some(ada.id.clone()) && !ui.has("apply-github-now")
    });
    assert_eq!(preview(), [workspace.id]);
    ui.pick_item("git-default", "grace, Token");
    ui.wait("the new inline action", |ui| ui.on("apply-github-now"));
    ui.click("apply-github-now");
    ui.wait("the action to go away", |ui| !ui.has("apply-github-now"));
    assert!(preview().is_empty());
    assert_eq!(default(&ui), Some(grace.id));
}

#[gpui_kit::test]
fn connecting_gh_uses_the_login_active_when_clicked(cx: &mut TestAppContext) {
    let hub = TestHub::builder().github_script(knowing_two()).build();
    hub.gh().logged_in("ada", TOKEN);
    let mut ui = in_git(cx, &hub);
    ui.click("git-connect");
    ui.wait("Ada offered", |ui| ui.on("git-use-gh"));
    hub.gh().logged_in("grace", ANOTHER);
    ui.click("git-use-gh");
    ui.wait("the panel closed and Grace became the default", |ui| {
        if ui.has("git-panel") {
            return false;
        }
        let Some(id) = default(ui) else { return false };
        let view = ui.view();
        let records = view.records();
        records.github_account(&id).is_some_and(|account| records.github_username(account).to_string() == "grace")
    });
}
