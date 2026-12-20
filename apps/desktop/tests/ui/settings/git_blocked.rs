#![cfg(test)]

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::fixtures::{github_account, github_app, github_user, observed};
use protocol::model::{
    GithubAccount, GithubAppId, GithubInstallation, GithubInstallationId, GithubLoginKind, GithubSettings,
    HeldGithubLogin, SentCredential, UnusableLogin,
};
use test_hub::TestHub;

use super::open_settings;
use crate::support::Ui;

fn in_git(cx: &mut TestAppContext, hub: TestHub) -> (TestHub, Ui<'_>) {
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-git");
    ui.wait("Git in Settings", |ui| ui.has("git-connect"));
    (hub, ui)
}

fn box_says(ui: &mut Ui<'_>) -> String {
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| window.find("git-blocked").label().unwrap().to_string()).unwrap()
}

fn sent(ui: &Ui<'_>) -> Option<SentCredential> {
    ui.view().records().hub_settings()?.github.as_ref()?.sent.clone()
}

fn blocked_for(ui: &Ui<'_>) -> Option<UnusableLogin> {
    match sent(ui)? {
        SentCredential::Blocked { why, .. } => Some(why),
        _ => None,
    }
}

/// GitHub settings that send workers a block for `account`. They're seeded, since the hub won't make an account whose
/// login can't be used the default, and a test's hub doesn't check its logins.
fn blocked_settings(account: &GithubAccount, why: UnusableLogin, reason: &str) -> GithubSettings {
    GithubSettings {
        account: Some(account.id.clone()),
        sent: Some(SentCredential::Blocked { account: account.id.clone(), why, reason: reason.to_string() }),
        left_to_machine: Vec::new(),
        set_up: Vec::new(),
    }
}

/// Its record says nothing of when an installation's token ends, so only the hub can say the default blocks.
#[gpui_kit::test]
fn a_default_installation_whose_next_token_github_wont_make_says_so_in_the_box_and_its_row(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut bot = github_account("gh-bot");
    bot.user = github_user(41);
    bot.held_login =
        Some(HeldGithubLogin { how: GithubLoginKind::App, connected_at_ms: 0, ends_at_ms: None, needs_sign_in: false });
    bot.installation =
        Some(GithubInstallation { app: GithubAppId::new(9), id: GithubInstallationId::new(70), on: github_user(2) });
    let reason = "The token of ada-roundhouse[bot], the default account, installed on adalabs, has ended, and \
                  Roundhouse is making another. Until it has, Roundhouse can't read pull requests, and agents on the \
                  providers it sets up can't push.";
    hub.github().add_app(&github_app(9));
    hub.github().add_account(&bot);
    hub.observe(observed::username(bot.id.clone(), "ada-roundhouse[bot]"));
    hub.observe(observed::installed_on(bot.id.clone(), "adalabs"));
    hub.github().set_settings(&blocked_settings(&bot, UnusableLogin::Renewing, reason));
    let (_hub, mut ui) = in_git(cx, hub);
    let row = format!("git-account-{}", bot.id);

    ui.wait("agents blocked", |ui| ui.has("git-blocked") && ui.shows_label(&row, "Renewing"));

    assert_eq!(blocked_for(&ui), Some(UnusableLogin::Renewing));
    assert!(bot.held_login.unwrap().ends_at_ms.is_none(), "its record says nothing of its token's end");
    let lead = "Roundhouse can't use its GitHub account. The token of ada-roundhouse[bot], the default account, \
                installed on adalabs, has ended, and Roundhouse is making another.";
    ui.wait("the box to name the bot", |ui| box_says(ui).starts_with(lead));
    let says = box_says(&mut ui);
    assert_eq!(says.matches("can't push").count(), 1, "the reason says it once: {says}");
    assert!(!ui.shows_label(&row, "Installed on adalabs"));
}

#[gpui_kit::test]
fn a_tokens_default_that_has_ended_says_so_in_the_box_and_its_row(cx: &mut TestAppContext) {
    // 2020-06-15 12:00:00 UTC
    const ENDED_MS: i64 = 1_592_222_400_000;
    let hub = TestHub::new();
    let mut account = github_account("gh-tok");
    account.held_login = Some(HeldGithubLogin {
        how: GithubLoginKind::Token,
        connected_at_ms: 0,
        ends_at_ms: Some(ENDED_MS),
        needs_sign_in: false,
    });
    let reason = "The token of ada, the default account, has ended. Renew it in Settings to use it again.";
    hub.github().add_account(&account);
    hub.observe(observed::username(account.id.clone(), "ada"));
    hub.github().set_settings(&blocked_settings(&account, UnusableLogin::Ended, reason));
    let (_hub, mut ui) = in_git(cx, hub);
    let row = format!("git-account-{}", account.id);

    ui.wait("agents blocked", |ui| ui.has("git-blocked") && ui.shows_label(&row, "Ended Jun 15, 2020"));

    assert_eq!(blocked_for(&ui), Some(UnusableLogin::Ended));
    let named = "The token of ada, the default account, has ended";
    ui.wait("the box to name the account", |ui| box_says(ui).contains(named));
    assert!(box_says(&mut ui).contains("Renew it"));
}

/// This happens after a Mac wakes past a sign-in's token's end, until the hub's next check renews it.
#[gpui_kit::test]
fn a_default_signed_in_whose_token_has_ended_says_its_being_renewed_in_amber(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut account = github_account("gh-signin");
    account.held_login = Some(HeldGithubLogin {
        how: GithubLoginKind::SignIn,
        connected_at_ms: 0,
        ends_at_ms: Some(1_000),
        needs_sign_in: false,
    });
    let reason = "The token of ada, the default account, has ended, and Roundhouse is renewing it.";
    hub.github().add_account(&account);
    hub.observe(observed::username(account.id.clone(), "ada"));
    hub.github().set_settings(&blocked_settings(&account, UnusableLogin::Renewing, reason));
    let (_hub, mut ui) = in_git(cx, hub);

    ui.wait("agents blocked", |ui| {
        ui.has("git-blocked") && ui.shows_label(&format!("git-account-{}", account.id), "Renewing")
    });

    assert_eq!(blocked_for(&ui), Some(UnusableLogin::Renewing));
    let named = "ada, the default account, has ended, and Roundhouse is renewing it";
    ui.wait("the box to name the account", |ui| box_says(ui).contains(named));
}
