//! What Git in Settings shows when the hub says agents are blocked for the default account: an installation whose next
//! token is being made (whose record says no end), an ended token, and a sign-in being renewed.

#![cfg(test)]

use client_core::fake_hub::World;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::fixtures::{github_account, github_app, github_user, observed};
use protocol::model::{
    GithubAccount, GithubAppId, GithubInstallation, GithubInstallationId, GithubLoginKind, GithubSettings,
    HeldGithubLogin, SentCredential, UnusableLogin,
};

use super::open_settings;
use crate::support::{FakeHub, Ui, open_on_the_world};

/// Opens Git in Settings on `world`.
fn in_git(cx: &mut TestAppContext, world: World) -> (FakeHub, Ui<'_>) {
    let (fake, mut ui) = open_on_the_world(cx, world);
    open_settings(&mut ui);
    ui.click("settings-page-git");
    ui.wait("Git in Settings", |ui| ui.has("git-connect"));
    (fake, ui)
}

/// What the box at the top of Added says, as it tells assistive apps.
fn box_says(ui: &mut Ui<'_>) -> String {
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| window.find("git-blocked").label().unwrap().to_string()).unwrap()
}

/// What the hub's settings say it sends every worker for the default, as the app has them.
fn sent(ui: &Ui<'_>) -> Option<SentCredential> {
    ui.view().records().hub_settings()?.github.as_ref()?.sent.clone()
}

/// Why the hub blocks every worker, as the app has the hub's settings say, if it does.
fn blocked_for(ui: &Ui<'_>) -> Option<UnusableLogin> {
    match sent(ui)? {
        SentCredential::Blocked { why, .. } => Some(why),
        _ => None,
    }
}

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
    let mut world = World::default();
    let mut bot = github_account("gh-bot");
    bot.user = github_user(41);
    bot.held_login =
        Some(HeldGithubLogin { how: GithubLoginKind::App, connected_at_ms: 0, ends_at_ms: None, needs_sign_in: false });
    bot.installation =
        Some(GithubInstallation { app: GithubAppId::new(9), id: GithubInstallationId::new(70), on: github_user(2) });
    let reason = "The token of ada-roundhouse[bot], the default account, installed on adalabs, has ended, and \
                  Roundhouse is making another. Until it has, Roundhouse can't read pull requests, and agents on the \
                  providers it sets up can't push.";
    world.github_apps = vec![github_app(9)];
    world.github_accounts = vec![bot.clone()];
    world.observe(observed::username(bot.id.clone(), "ada-roundhouse[bot]"));
    world.observe(observed::installed_on(bot.id.clone(), "adalabs"));
    world.github = Some(blocked_settings(&bot, UnusableLogin::Renewing, reason));
    let (_fake, mut ui) = in_git(cx, world);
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
    let mut world = World::default();
    let mut account = github_account("gh-tok");
    account.held_login = Some(HeldGithubLogin {
        how: GithubLoginKind::Token,
        connected_at_ms: 0,
        ends_at_ms: Some(ENDED_MS),
        needs_sign_in: false,
    });
    let reason = "The token of ada, the default account, has ended. Renew it in Settings to use it again.";
    world.github_accounts = vec![account.clone()];
    world.observe(observed::username(account.id.clone(), "ada"));
    world.github = Some(blocked_settings(&account, UnusableLogin::Ended, reason));
    let (_fake, mut ui) = in_git(cx, world);
    let row = format!("git-account-{}", account.id);

    ui.wait("agents blocked", |ui| ui.has("git-blocked") && ui.shows_label(&row, "Ended Jun 15, 2020"));

    assert_eq!(blocked_for(&ui), Some(UnusableLogin::Ended));
    let named = "The token of ada, the default account, has ended";
    ui.wait("the box to name the account", |ui| box_says(ui).contains(named));
    assert!(box_says(&mut ui).contains("Renew it"));
}

/// As after a Mac wakes past a sign-in's token's end, before the hub's next check has renewed it.
#[gpui_kit::test]
fn a_default_signed_in_whose_token_has_ended_says_its_being_renewed_in_amber(cx: &mut TestAppContext) {
    let mut world = World::default();
    let mut account = github_account("gh-signin");
    account.held_login = Some(HeldGithubLogin {
        how: GithubLoginKind::SignIn,
        connected_at_ms: 0,
        ends_at_ms: Some(1_000),
        needs_sign_in: false,
    });
    let reason = "The token of ada, the default account, has ended, and Roundhouse is renewing it.";
    world.github_accounts = vec![account.clone()];
    world.observe(observed::username(account.id.clone(), "ada"));
    world.github = Some(blocked_settings(&account, UnusableLogin::Renewing, reason));
    let (_fake, mut ui) = in_git(cx, world);

    ui.wait("agents blocked", |ui| {
        ui.has("git-blocked") && ui.shows_label(&format!("git-account-{}", account.id), "Renewing")
    });

    assert_eq!(blocked_for(&ui), Some(UnusableLogin::Renewing));
    let named = "ada, the default account, has ended, and Roundhouse is renewing it";
    ui.wait("the box to name the account", |ui| box_says(ui).contains(named));
}
