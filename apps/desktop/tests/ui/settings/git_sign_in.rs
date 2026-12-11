#![cfg(test)]

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::model::{GithubLoginKind, GithubSignInId, GithubSignInStatus};
use test_hub::{Asked, GithubAnswer, GithubGate, GithubScript, TestHub};

use super::git::default;
use super::{open_settings, settings_showing};
use crate::support::Ui;

const TOKEN: &str = "gho_made_up_for_sign_in";
const REFRESH: &str = "ghr_made_up_for_sign_in";

fn in_git_with(cx: &mut TestAppContext, script: GithubScript) -> (TestHub, Ui<'_>, Asked) {
    let hub = TestHub::builder().github_script(script).build();
    let asked = hub.asked();
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-git");
    ui.wait("Git in Settings", |ui| ui.on("git-connect"));
    (hub, ui, asked)
}

fn started_id(asked: &Asked) -> GithubSignInId {
    asked.last("github_sign_in_start").unwrap()["id"].as_str().unwrap().into()
}

fn says(ui: &mut Ui<'_>) -> String {
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| window.find("git-panel-says").label().unwrap().to_string()).unwrap()
}

fn statuses(ui: &Ui<'_>) -> Vec<GithubSignInStatus> {
    ui.view().records().github_sign_ins().map(|sign_in| sign_in.status.clone()).collect()
}

#[gpui_kit::test]
fn a_sign_in_shows_its_code_while_it_waits_and_ends_signed_in_as_the_default(cx: &mut TestAppContext) {
    let gate = GithubGate::closed();
    let script = GithubScript {
        codes: vec![GithubAnswer::code("dev-1", 900, 0)],
        polls: vec![(
            "dev-1",
            vec![GithubAnswer::After(gate.clone(), Box::new(GithubAnswer::granted(TOKEN, REFRESH)))],
        )],
        users: vec![(TOKEN, GithubAnswer::user(7, "ada", None))],
        ..GithubScript::default()
    };
    let (_hub, mut ui, _asked) = in_git_with(cx, script);

    ui.click("git-connect");
    ui.click("git-sign-in");

    ui.wait("the code", |ui| ui.has("git-code"));
    assert!(ui.has("git-open-address") && ui.has("git-cancel"));
    assert!(ui.off("git-connect"), "while a panel is open there");

    gate.open();

    ui.wait("Done", |ui| ui.has("git-close"));
    ui.wait("the account", |ui| !ui.view().records().github_accounts().is_empty());
    let account = ui.view().records().github_accounts()[0].clone();
    ui.wait("its username", |ui| ui.view().records().github_username(&account).to_string() == "ada");
    assert_eq!(account.held_login.map(|held| held.how), Some(GithubLoginKind::SignIn));
    ui.wait("the first account to be the default", |ui| default(ui) == Some(account.id.clone()));
    let expected = "Signed in as ada. It's the default, so agents push as it wherever Roundhouse sets up GitHub.";
    ui.wait("the panel to say signed in as ada", |ui| says(ui) == expected);
    assert!(!ui.has("git-sign-in-again"));

    ui.click("git-close");

    assert!(!ui.has("git-panel"));
    assert!(ui.has(format!("git-more-{}", account.id)));
}

#[gpui_kit::test]
fn a_sign_in_that_isnt_approved_says_how_it_ended_and_offers_to_sign_in_again(cx: &mut TestAppContext) {
    let (first_gate, second_gate, third_gate) = (GithubGate::closed(), GithubGate::closed(), GithubGate::closed());
    let after =
        |gate: &GithubGate, error| GithubAnswer::After(gate.clone(), Box::new(GithubAnswer::device_flow_error(error)));
    let script = GithubScript {
        codes: vec![
            GithubAnswer::code("dev-1", 900, 0),
            GithubAnswer::code("dev-2", 900, 0),
            GithubAnswer::code("dev-3", 900, 0),
        ],
        polls: vec![
            ("dev-1", vec![after(&first_gate, "access_denied")]),
            ("dev-2", vec![after(&second_gate, "expired_token")]),
            ("dev-3", vec![after(&third_gate, "device_flow_disabled")]),
        ],
        ..GithubScript::default()
    };
    let (_hub, mut ui, asked) = in_git_with(cx, script);
    ui.click("git-connect");

    ui.click("git-sign-in");
    ui.wait("the code", |ui| ui.has("git-code"));
    first_gate.open();
    ui.wait("the refusal", |ui| ui.has("git-sign-in-again"));
    assert_eq!(statuses(&ui), [GithubSignInStatus::Refused]);
    assert_eq!(says(&mut ui), "You refused it on GitHub, so nothing was connected.");

    ui.click("git-sign-in-again");
    ui.wait("the second code", |ui| ui.has("git-code") && asked.count("github_sign_in_start") == 2);
    second_gate.open();
    ui.wait("the code's end", |ui| statuses(ui).contains(&GithubSignInStatus::Ended) && ui.has("git-sign-in-again"));
    assert!(says(&mut ui).starts_with("The sign-in ended before it was approved on GitHub"));

    ui.click("git-sign-in-again");
    ui.wait("the third code", |ui| ui.has("git-code") && asked.count("github_sign_in_start") == 3);
    third_gate.open();
    ui.wait("the failure", |ui| {
        statuses(ui).iter().any(|s| matches!(s, GithubSignInStatus::Failed { .. })) && ui.has("git-sign-in-again")
    });
    assert_eq!(says(&mut ui), "GitHub said device_flow_disabled: Made up.", "it says why, as the hub does");
    assert!(ui.view().records().github_accounts().is_empty(), "nothing was connected");
}

type Cancel = fn(&mut Ui<'_>);

#[gpui_kit::test]
fn cancelling_a_sign_in_has_the_hub_stop_waiting_and_puts_its_panel_away(cx: &mut TestAppContext) {
    let script = GithubScript {
        codes: vec![GithubAnswer::code("dev-1", 900, 0), GithubAnswer::code("dev-2", 900, 0)],
        polls: vec![("dev-1", vec![GithubAnswer::Never]), ("dev-2", vec![GithubAnswer::Never])],
        ..GithubScript::default()
    };
    let (_hub, mut ui, asked) = in_git_with(cx, script);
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
        ui.wait("the app to hear it", |ui| {
            ui.view().records().github_sign_ins().any(|s| s.id == id && s.status == GithubSignInStatus::Cancelled)
        });
        assert!(!ui.has("git-panel"), "{way}: one that ended shows only in the panel that showed it waiting");
        assert!(ui.on("git-connect"), "{way}");
    }
}
