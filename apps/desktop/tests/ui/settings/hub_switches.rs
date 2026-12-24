use gpui_kit::TestAppContext;
use protocol::client::switches::{HubSwitchesClient, SetOutcome, Switch};
use protocol::model::HubSettings;
use test_hub::TestHub;

use super::open_settings;
use crate::support::{self, Ui};

pub(super) const KEEP_AWAKE: &str = "Keep computer awake while agents are working";
const SKIP_SAFETY_CHECKS: &str = "Skip Claude’s safety checks";
const ALLOW_CODEX_APPS: &str = "Allow Codex apps";
const BROWSER: &str = "Let agents use a browser";
const UPDATE_AUTOMATICALLY: &str = "Update automatically";

fn switch(ui: &mut Ui<'_>, name: &str) -> (bool, bool) {
    let switch = &ui.labelled(name)[0];
    (switch.checked() == Some(true), switch.disabled() != Some(true))
}

fn keep_awake_switch(ui: &mut Ui<'_>) -> (bool, bool) {
    switch(ui, KEEP_AWAKE)
}

fn before_switches_arrive(ui: &mut Ui<'_>) {
    assert_eq!(keep_awake_switch(ui), (false, false));
    assert!(ui.labelled(BROWSER).is_empty());
    ui.click("settings-page-hub-updates");
    assert!(ui.labelled(UPDATE_AUTOMATICALLY).is_empty());

    let view = ui.view();
    let masked = view.records().hub_settings().unwrap();
    assert!(masked.keep_awake);
    let hidden = [
        masked.browser_on,
        masked.auto_update,
        masked.computer_on,
        masked.codex_apps_on,
        masked.allow_asked_in_full_access,
    ];
    assert_eq!(hidden, [None; 5]);

    ui.click("settings-page-agents");
    ui.wait("the independent machine information", |ui| ui.has("local-installation"));
    assert!(!ui.has("preferences"));
}

fn flip_switch(ui: &mut Ui<'_>, hub: &TestHub, label: &str, changes: &[bool], read: fn(&HubSettings) -> Option<bool>) {
    assert_eq!(switch(ui, label), (!changes[0], true));
    for &expected in changes {
        ui.click_label(label);
        ui.wait(label, |_| read(&hub.hub_settings()) == Some(expected));
        ui.wait(label, |ui| switch(ui, label) == (expected, true));
    }
}

fn check_agent_switches(ui: &mut Ui<'_>, hub: &TestHub) {
    ui.click("settings-page-agents");
    ui.wait("Claude settings", |ui| ui.has("preferences"));
    ui.click("preferences");
    flip_switch(ui, hub, SKIP_SAFETY_CHECKS, &[true, false], |s| s.allow_asked_in_full_access);
    ui.click("all-logins");
    ui.click("codex");
    ui.wait("Codex settings", |ui| ui.has("preferences"));
    ui.click("preferences");
    flip_switch(ui, hub, ALLOW_CODEX_APPS, &[true, false], |s| s.codex_apps_on);
}

#[gpui_kit::test]
fn each_switch_for_the_hubs_own_settings_changes_it_and_shows_what_the_hub_says_whoever_chose_it(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::builder().agents(agents::descriptions()).build_info(test_hub::HubBuild::as_service()).build();
    hub.update_hub_settings(|settings| settings.keep_awake = false);
    hub.wire().mask_switches();
    let (_dir, source) = support::direct_source(&hub);
    let gate = waiting::Gate::closed();
    let held = gate.clone();
    let connect = hub.connector_allowing(move |request| {
        let waiting = (request.method.name == "HubSwitches.current").then(|| held.clone());
        async move {
            if let Some(gate) = waiting {
                gate.opened().await;
            }
            true
        }
    });
    let mut ui = Ui::open_on_source(cx, source.with_direct(connect));
    open_settings(&mut ui);
    ui.click("settings-page-hub-general");
    before_switches_arrive(&mut ui);
    gate.open();
    ui.wait("Claude preferences after the switch read", |ui| ui.has("preferences"));
    ui.click("settings-page-hub-general");
    ui.wait("Keep awake to show what was chosen before the app opened", |ui| keep_awake_switch(ui) == (false, true));
    flip_switch(&mut ui, &hub, KEEP_AWAKE, &[true], |s| Some(s.keep_awake));
    let saved = std::fs::read_to_string(ui.settings_file()).unwrap_or_default();
    assert!(!saved.contains("keep_awake"), "it's the hub's to keep, not the app's: {saved}");
    flip_switch(&mut ui, &hub, KEEP_AWAKE, &[false], |s| Some(s.keep_awake));

    check_agent_switches(&mut ui, &hub);

    ui.click("settings-page-hub-general");
    assert_eq!(keep_awake_switch(&mut ui), (false, true));
    flip_switch(&mut ui, &hub, BROWSER, &[true], |s| s.browser_on);
    assert!(ui.labelled(UPDATE_AUTOMATICALLY).is_empty());
    ui.click("settings-page-hub-updates");
    flip_switch(&mut ui, &hub, UPDATE_AUTOMATICALLY, &[false], |s| s.auto_update);
    ui.click("settings-page-hub-general");
    hub.update_hub_settings(|settings| settings.keep_awake = true);
    ui.wait("Keep awake to show what another client chose", |ui| keep_awake_switch(ui) == (true, true));

    let other = test_hub::block_on(async {
        HubSwitchesClient::new(hub.hub().seven_for_test("other", tokio::runtime::Handle::current()))
    });
    let set = |on| assert_eq!(other.set(Switch::KeepAwake, on).enqueue().unwrap().wait(), Ok(SetOutcome::Applied));
    for (outcome, updates) in [(SetOutcome::Applied, &[false, true][..]), (SetOutcome::Unavailable, &[false][..])] {
        let calls = hub.asked().count("HubSwitches.set");
        let reply = hub.wire().hold_seven_replies("HubSwitches.set", outcome);
        ui.click_label(KEEP_AWAKE);
        ui.wait("the pending switch", |ui| reply.held() == 1 && keep_awake_switch(ui) == (true, false));
        assert!(switch(&mut ui, BROWSER).1, "a pending Keep awake edit disabled the browser switch");
        for &on in updates {
            set(on);
            ui.wait("the newer switch value", |ui| keep_awake_switch(ui) == (on, false));
        }
        let (last, refused) = (*updates.last().unwrap(), outcome == SetOutcome::Unavailable);
        reply.let_go();
        ui.wait("the switch reply", |ui| {
            keep_awake_switch(ui) == (last, true) && ui.has(format!("refused-{KEEP_AWAKE}")) == refused
        });
        assert!(!ui.has(format!("refused-{BROWSER}")));
        assert_eq!(hub.asked().count("HubSwitches.set"), calls + 1);
    }
}

#[gpui_kit::test]
fn a_hub_that_cant_run_a_browser_or_doesnt_update_itself_has_no_switch_for_either(cx: &mut TestAppContext) {
    let hub = TestHub::builder().runs_no_browser().build();
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);

    ui.click("settings-page-hub-general");
    ui.wait("the hub's settings to show", |ui| keep_awake_switch(ui) == (true, true));

    assert!(ui.labelled(BROWSER).is_empty(), "no switch for a hub that can't run a browser");
    ui.click("settings-page-hub-updates");
    assert!(ui.labelled(UPDATE_AUTOMATICALLY).is_empty(), "no switch for a hub that doesn't update itself");
}
