#![cfg(test)]

use gpui_kit::{ElementId, SharedString, TestAppContext};
use protocol::client::github_apps::GithubManifestCode;
use protocol::model::{GithubAccountId, GithubApp};
use test_hub::TestHub;

use super::git::{default, in_git};
use super::git_app::{CODE, installed_as_set, making, on_adalabs};
use crate::support::{MENU, Ui};

const LOOKED: &str = "get /app/installations?";

fn made(hub: &TestHub) -> GithubApp {
    hub.connect("test").unwrap().github_app_make(GithubManifestCode::new(CODE)).unwrap()
}

fn installation(hub: &TestHub) -> GithubAccountId {
    let accounts = hub.connect("test").unwrap().records().unwrap().github_accounts;
    accounts.into_iter().find(|account| account.installation.is_some()).unwrap().id
}

fn offers(ui: &mut Ui<'_>, label: &str) -> bool {
    let menu = ElementId::Name(MENU.into());
    ui.labelled(label).iter().any(|found| found.path().contains(&menu))
}

fn open_menu(ui: &mut Ui<'_>, button: impl Into<SharedString>) {
    ui.click(ElementId::Name(button.into()));
    ui.wait("the menu", |ui| ui.has(MENU));
}

fn held(hub: &TestHub, id: &GithubAccountId) -> bool {
    let accounts = hub.connect("test").unwrap().records().unwrap().github_accounts;
    accounts.iter().any(|account| &account.id == id && account.held_login.is_some())
}

/// Whether the window's copy of the account's record holds no login, which its menu goes by. Its row's label goes by
/// the hub's settings, which can reach the window first.
fn without_login(ui: &Ui<'_>, id: &GithubAccountId) -> bool {
    ui.view().records().github_account(id).is_some_and(|account| account.held_login.is_none())
}

#[gpui_kit::test]
fn an_installation_is_a_row_as_the_default_and_its_menu_disconnects_it_and_connects_it_again(cx: &mut TestAppContext) {
    let hub = TestHub::builder().github_script(making(vec![on_adalabs()])).build();
    made(&hub);
    let bot = installation(&hub);
    let mut ui = in_git(cx, &hub);
    let row = format!("git-account-{bot}");
    ui.wait("its row", |ui| ui.has(row.clone()));
    assert_eq!(default(&ui), Some(bot.clone()));
    assert!(ui.has(format!("{row}-default")));
    assert!(ui.shows_label(&row, "Installed on adalabs"));

    open_menu(&mut ui, format!("git-more-{bot}"));
    assert!(offers(&mut ui, "Disconnect") && offers(&mut ui, "Remove app"));
    assert!(!offers(&mut ui, "Make default"), "it's the default");
    ui.click_menu_item("Disconnect");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("disconnect-github-account-act");

    ui.wait("agents blocked, and its record without a login", |ui| {
        ui.has("git-blocked") && ui.shows_label(&row, "Disconnected") && without_login(ui, &bot)
    });
    assert!(!held(&hub, &bot));
    open_menu(&mut ui, format!("git-more-{bot}"));
    assert!(offers(&mut ui, "Connect again") && offers(&mut ui, "Install on GitHub"));
    ui.click_menu_item("Connect again");

    ui.wait("it connected again", |ui| ui.shows_label(&row, "Installed on adalabs") && !ui.has("git-blocked"));
    assert!(held(&hub, &bot));
}

#[gpui_kit::test]
fn removing_an_app_asks_first_and_the_hub_forgets_it_leaving_its_installation_the_default(cx: &mut TestAppContext) {
    let hub = TestHub::builder().github_script(making(vec![on_adalabs()])).build();
    made(&hub);
    let bot = installation(&hub);
    let mut ui = in_git(cx, &hub);
    ui.wait("its row", |ui| ui.has(format!("git-more-{bot}")));

    open_menu(&mut ui, format!("git-more-{bot}"));
    ui.click_menu_item("Remove app");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("remove-github-app-keep");
    ui.wait_for_every_call();
    assert_eq!(
        hub.connect("test").unwrap().records().unwrap().github_apps.len(),
        1,
        "nothing is removed without asking"
    );

    open_menu(&mut ui, format!("git-more-{bot}"));
    ui.click_menu_item("Remove app");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("remove-github-app-act");

    ui.wait("the app gone", |ui| ui.view().records().github_apps().is_empty() && ui.has("git-blocked"));
    assert!(hub.connect("test").unwrap().records().unwrap().github_apps.is_empty());
    assert!(!held(&hub, &bot), "its installation's login went with it");
    assert_eq!(default(&ui), Some(bot), "and stays the default");
}

#[gpui_kit::test]
fn an_app_installed_nowhere_says_so_and_installing_it_from_its_row_waits_for_it(cx: &mut TestAppContext) {
    let (installed, script) = installed_as_set();
    let hub = TestHub::builder().github_script(script).build();
    let app = made(&hub);
    let mut ui = in_git(cx, &hub);
    let row = format!("git-app-{}", app.id);
    let github = hub.github().stand_in().unwrap();
    let looked = |_: &mut Ui<'_>| {
        let count = github.asked().iter().filter(|asked| asked.starts_with(LOOKED)).count();
        format!("GitHub was asked for its installations {count} times")
    };
    ui.wait_saying("its row", |ui| ui.has(row.clone()), looked);
    assert!(ui.shows_label(&row, "Not installed"));

    open_menu(&mut ui, format!("git-more-app-{}", app.id));
    assert!(offers(&mut ui, "Check again") && offers(&mut ui, "Remove app"));
    ui.click_menu_item("Install on GitHub");

    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://github.com/apps/ada-roundhouse/installations/new"));
    assert!(ui.has("git-check-again"), "the panel waits for it");
    installed.set(on_adalabs());
    ui.click("git-check-again");
    ui.wait("Done", |ui| ui.has("git-close"));
    assert!(!ui.has(row), "it's installed, so its installation's row has its place");
}
