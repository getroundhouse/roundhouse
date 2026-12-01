//! Signing in with GitHub from Git in Settings: the code while it waits, each way it ends as the hub's record says,
//! and cancelling it.

#![cfg(test)]

use client_core::fake_hub::{Asked, World};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::fixtures::{github_account, github_sign_in, observed};
use protocol::model::{
    GithubLoginKind, GithubSignIn, GithubSignInId, GithubSignInStatus, HeldGithubLogin, Observation, Record, Rev,
};

use super::git::default;
use super::{open_settings, settings_showing};
use crate::support::{FakeHub, Ui, open_on_the_world};

/// Opens Git in Settings on a fake hub whose `GithubSignInStart` answers `Waiting`.
fn in_git(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, Asked, Rev) {
    let mut world = World::default();
    let asked = world.asked.clone();
    world.github = Some(protocol::model::GithubSettings {
        account: None,
        sent: None,
        left_to_machine: Vec::new(),
        set_up: Vec::new(),
    });
    world.sign_in_answer = Some(github_sign_in("s-1").status);
    let later = world.after();
    let (fake, mut ui) = open_on_the_world(cx, world);
    open_settings(&mut ui);
    ui.click("settings-page-git");
    ui.wait("Git in Settings", |ui| ui.on("git-connect"));
    (fake, ui, asked, later)
}

/// The sign-in ID the app most recently asked the hub to start.
fn started_id(asked: &Asked) -> GithubSignInId {
    asked.last("github_sign_in_start").unwrap()["id"].as_str().unwrap().into()
}

/// What the panel says under its title, as it tells assistive apps.
fn says(ui: &mut Ui<'_>) -> String {
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| window.find("git-panel-says").label().unwrap().to_string()).unwrap()
}

/// How each sign-in the app has a record of stands.
fn statuses(ui: &Ui<'_>) -> Vec<GithubSignInStatus> {
    ui.view().records().github_sign_ins().map(|sign_in| sign_in.status.clone()).collect()
}

#[gpui_kit::test]
fn a_sign_in_shows_its_code_while_it_waits_and_ends_signed_in_as_the_default(cx: &mut TestAppContext) {
    let (_fake, mut ui, asked, later) = in_git(cx);

    ui.click("git-connect");
    ui.click("git-sign-in");

    ui.wait("the code", |ui| ui.has("git-code"));
    assert!(ui.has("git-open-address") && ui.has("git-cancel"));
    assert!(ui.off("git-connect"), "while a panel is open there");
    let id = started_id(&asked);
    let feed = ui.view().feed().unwrap();

    let mut account = github_account("gh-1");
    account.held_login = Some(HeldGithubLogin {
        how: GithubLoginKind::SignIn,
        connected_at_ms: 0,
        ends_at_ms: None,
        needs_sign_in: false,
    });
    account.rev = Rev::new(later.get() + 1);
    let mut username = observed::username(account.id.clone(), "ada");
    if let Observation::GithubUsername { rev, .. } = &mut username {
        *rev = Rev::new(later.get() + 2);
    }
    let mut settings = ui.view().records().hub_settings().cloned().unwrap();
    settings.github = Some(protocol::model::GithubSettings {
        account: Some(account.id.clone()),
        sent: None,
        left_to_machine: Vec::new(),
        set_up: Vec::new(),
    });
    settings.rev = Rev::new(later.get() + 3);
    let approved = GithubSignIn {
        id,
        status: GithubSignInStatus::Approved { account: account.id.clone() },
        rev: Rev::new(later.get() + 4),
    };
    feed.take_record(Record::GithubAccount(account.clone()));
    feed.take_observation(username);
    feed.take_record(Record::HubSettings(settings));
    feed.take_record(Record::GithubSignIn(approved));

    ui.wait("Done", |ui| ui.has("git-close"));
    ui.wait("the account", |ui| !ui.view().records().github_accounts().is_empty());
    ui.wait("its username", |ui| ui.view().records().github_username(&account).to_string() == "ada");
    assert_eq!(account.held_login.map(|held| held.how), Some(GithubLoginKind::SignIn));
    ui.wait("the first account to be the default", |ui| default(ui) == Some(account.id.clone()));
    assert_eq!(
        says(&mut ui),
        "Signed in as ada. It's the default, so agents push as it wherever Roundhouse sets up GitHub."
    );
    assert!(!ui.has("git-sign-in-again"));

    ui.click("git-close");

    assert!(!ui.has("git-panel"));
    assert!(ui.has(format!("git-more-{}", account.id)));
}

#[gpui_kit::test]
fn a_sign_in_that_isnt_approved_says_how_it_ended_and_offers_to_sign_in_again(cx: &mut TestAppContext) {
    let (_fake, mut ui, asked, later) = in_git(cx);
    let feed = ui.view().feed().unwrap();
    let mut rev = later.get();
    let mut next_rev = || {
        rev += 1;
        Rev::new(rev)
    };
    ui.click("git-connect");

    ui.click("git-sign-in");
    ui.wait("the code", |ui| ui.has("git-code"));
    let first = started_id(&asked);
    feed.take_record(Record::GithubSignIn(GithubSignIn {
        id: first,
        status: GithubSignInStatus::Refused,
        rev: next_rev(),
    }));
    ui.wait("the refusal", |ui| ui.has("git-sign-in-again"));
    assert_eq!(statuses(&ui), [GithubSignInStatus::Refused]);
    assert_eq!(says(&mut ui), "You refused it on GitHub, so nothing was connected.");

    ui.click("git-sign-in-again");
    ui.wait("the second code", |ui| ui.has("git-code") && asked.count("github_sign_in_start") == 2);
    let second = started_id(&asked);
    feed.take_record(Record::GithubSignIn(GithubSignIn {
        id: second,
        status: GithubSignInStatus::Ended,
        rev: next_rev(),
    }));
    ui.wait("the code's end", |ui| statuses(ui).contains(&GithubSignInStatus::Ended) && ui.has("git-sign-in-again"));
    assert!(says(&mut ui).starts_with("The sign-in ended before it was approved on GitHub"));

    ui.click("git-sign-in-again");
    ui.wait("the third code", |ui| ui.has("git-code") && asked.count("github_sign_in_start") == 3);
    let third = started_id(&asked);
    let message = "GitHub has device flow turned off for this app.".to_string();
    feed.take_record(Record::GithubSignIn(GithubSignIn {
        id: third,
        status: GithubSignInStatus::Failed { message: message.clone() },
        rev: next_rev(),
    }));
    ui.wait("the failure", |ui| {
        statuses(ui).iter().any(|s| matches!(s, GithubSignInStatus::Failed { .. })) && ui.has("git-sign-in-again")
    });
    assert_eq!(says(&mut ui), message, "it says why, as the hub does");
    assert!(ui.view().records().github_accounts().is_empty(), "nothing was connected");
}

/// A way to cancel a sign-in from its panel.
type Cancel = fn(&mut Ui<'_>);

/// Cancelled by its button, then by Escape, which does the same, and leaves Settings showing.
#[gpui_kit::test]
fn cancelling_a_sign_in_has_the_hub_stop_waiting_and_puts_its_panel_away(cx: &mut TestAppContext) {
    let (_fake, mut ui, asked, later) = in_git(cx);
    let feed = ui.view().feed().unwrap();
    let mut rev = later.get();
    let ways: [(&str, Cancel); 2] = [("Cancel", |ui| ui.click("git-cancel")), ("Escape", |ui| ui.press("escape"))];

    for (index, (way, cancel)) in ways.into_iter().enumerate() {
        ui.click("git-connect");
        ui.click("git-sign-in");
        ui.wait("the code", |ui| ui.has("git-code") && asked.count("github_sign_in_start") == index + 1);
        let id = started_id(&asked);

        cancel(&mut ui);

        assert!(!ui.has("git-panel"), "{way}");
        assert!(settings_showing(&mut ui), "{way}");
        ui.wait("the hub to be told to cancel it", |_| {
            asked.last("github_sign_in_cancel").and_then(|v| v.get("id")?.as_str().map(str::to_string))
                == Some(id.to_string())
        });
        rev += 1;
        feed.take_record(Record::GithubSignIn(GithubSignIn {
            id,
            status: GithubSignInStatus::Cancelled,
            rev: Rev::new(rev),
        }));
        ui.wait("the app to hear it", |ui| statuses(ui).contains(&GithubSignInStatus::Cancelled));
        assert!(!ui.has("git-panel"), "{way}: one that ended shows only in the panel that showed it waiting");
        assert!(ui.on("git-connect"), "{way}");
    }
}
