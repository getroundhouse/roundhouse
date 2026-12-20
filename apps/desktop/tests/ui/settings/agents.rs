#![cfg(test)]

use std::path::PathBuf;

use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::model::{Account, AccountId, AgentKind, LoginToken, Reserve};
use test_hub::TestHub;

use super::made_up::{DAY_MS, added, holding_logins, in_agents_of};
use super::{open_settings, settings_showing};
use crate::support::{Ui, click, direct_source, files_holding};

const TOKEN: &str = "a-made-up-token";

/// Opens the app on the Agents page of Settings, once the hub has said what makes a login, so Connect account is on.
fn in_agents<'a>(cx: &'a mut TestAppContext, hub: &TestHub) -> Ui<'a> {
    let mut ui = Ui::open_on(cx, hub);
    to_agents(&mut ui);
    ui
}

pub(super) fn to_agents(ui: &mut Ui<'_>) {
    open_settings(ui);
    ui.click("settings-page-agents");
    ui.wait("Connect account to be on", |ui| ui.on("accounts-connect"));
}

pub(super) fn record(ui: &Ui<'_>, id: &AccountId) -> Option<Account> {
    ui.view().records().account(id).cloned()
}

fn called(ui: &Ui<'_>, name: &str) -> Option<Account> {
    ui.view().records().accounts().find(|account| account.name.as_deref() == Some(name)).cloned()
}

/// The accounts as the hub says when asked, rather than as the app shows them.
fn the_hubs(hub: &TestHub) -> Vec<Account> {
    hub.connect("test").unwrap().records().unwrap().accounts
}

fn connected(hub: &TestHub, name: &str, token: &str) -> AccountId {
    hub.connect("test").unwrap().account_connect(AgentKind::Claude, name, LoginToken::new(token), None).unwrap().id
}

pub(super) fn id(prefix: &str, account: &AccountId) -> SharedString {
    format!("{prefix}-{account}").into()
}

pub(super) fn says(ui: &mut Ui<'_>, account: &AccountId) -> String {
    ui.frame();
    let said = format!("account-{account}");
    ui.cx.update_window(ui.handle, |_, window, _| window.find(said).label().unwrap().to_string()).unwrap()
}

fn typed_where_the_cursor_is(ui: &mut Ui<'_>) -> Option<String> {
    ui.frame();
    ui.cx
        .update_window(ui.handle, |_, window, cx| window.focused_input(cx).map(|input| input.value(cx).to_string()))
        .unwrap()
}

#[gpui_kit::test]
fn local_installation_opens_the_hubs_agent_installations_from_agents(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build();
    let mut ui = in_agents(cx, &hub);
    ui.wait("local installation", |ui| ui.on("local-installation"));
    ui.click("local-installation");
    ui.wait("Claude installation", |ui| ui.on("cli-claude"));
    assert!(!ui.has("accounts-connect"));
}

#[gpui_kit::test]
fn machine_logins_follow_provider_labels_while_agents_is_open(cx: &mut TestAppContext) {
    use protocol::client::machines::{ChangeProvider, MachineLogin, ProviderChange, ReadMachineInfo};
    use protocol::client::{ClientRequest, ClientResponse};
    use protocol::model::{AgentAccount, ProviderSettings};

    let hub = TestHub::new();
    let editor = hub.connect("editor").unwrap();
    let remote = editor.records().unwrap().providers.into_iter().find(|p| p.name.as_str() == "remote").unwrap();
    let mut info = editor.call(ReadMachineInfo {}).unwrap();
    for name in ["remote", "retired"] {
        info.logins.push(MachineLogin {
            agent: AgentKind::Claude,
            provider: name.into(),
            instance: "one".into(),
            machine: "maple".into(),
            identity: AgentAccount { logged_in: true, ..Default::default() },
            read_at_ms: test_hub::NOW_MS,
        });
    }
    hub.wire().respond(
        |r| matches!(r, ClientRequest::MachineInfo(_)),
        move |_| Ok(ClientResponse::MachineInfo(info.clone())),
    );
    let mut ui = Ui::open_with_provider_list(cx, &hub);
    to_agents(&mut ui);
    ui.wait("Local and both machine logins", |ui| {
        ui.on("local-installation")
            && ui.label("machine-remote-one").is_some_and(|text| text.contains("remote · maple"))
            && ui.label("machine-retired-one").is_some_and(|text| text.contains("retired · maple"))
    });

    let settings = ProviderSettings { label: Some("Build farm".into()), ..Default::default() };
    editor
        .call(ChangeProvider {
            name: remote.name,
            expected: Some(remote.rev),
            change: ProviderChange::Save { settings },
        })
        .unwrap();

    ui.wait("the new label beside the same machine", |ui| {
        ui.label("machine-remote-one").is_some_and(|text| text.contains("Build farm · maple"))
    });
    assert!(ui.view().records().providers().is_empty());
}

// Goes at client protocol 7. This hub predates machine info and the Claude-only permission.
#[gpui_kit::test]
fn an_older_hub_keeps_account_defaults_without_showing_new_controls(cx: &mut TestAppContext) {
    use protocol::client::{ApiError, ClientRequest, ErrorCode};

    let hub = holding_logins(vec![added("work", "Work", 30 * DAY_MS)]);
    hub.wire().refuse(
        |r| matches!(r, ClientRequest::MachineInfo(_)),
        ApiError::new(ErrorCode::Unsupported, "No machine information"),
    );
    let asked = hub.asked();
    let (_hub, mut ui) = in_agents_of(cx, hub);
    ui.wait("machine information request", |_| asked.count("machine_info") > 0);
    ui.click("preferences");
    assert!(ui.has("account-default-claude"));
    assert!(!ui.has("skip-checks"));
    assert!(!ui.has("local-installation"));
    ui.click("settings-page-providers");
    ui.wait("the Local provider to appear", |ui| ui.has("provider-local"));
    ui.click("provider-local");
    ui.wait("the Local provider", |ui| ui.has("test-provider"));
    assert!(!ui.has("Agent installations"));
}

#[gpui_kit::test]
fn choosing_a_default_updates_the_hub_and_other_clients_and_opening_a_login_preserves_it(cx: &mut TestAppContext) {
    let (work, personal) = (added("acc-1", "Work", 30 * DAY_MS), added("acc-2", "Personal", 30 * DAY_MS));
    let (work_id, personal_id) = (work.id.clone(), personal.id.clone());
    let hub = holding_logins(vec![work, personal]);
    let (hub, mut ui) = in_agents_of(cx, hub);
    let selected =
        |ui: &Ui<'_>| ui.view().records().hub_settings().unwrap().account_defaults.as_ref().unwrap()[0].account.clone();
    assert_eq!(selected(&ui), work_id);
    ui.click(id("account", &personal_id));
    assert!(ui.has(id("details", &personal_id)));
    assert_eq!(selected(&ui), work_id);
    ui.click("preferences");
    ui.click("account-default-claude");
    ui.click_menu_item("Personal");

    ui.wait("the new default", |ui| selected(ui) == personal_id);
    assert_eq!(hub.hub_settings().account_defaults.unwrap()[0].account, personal_id);
}

#[gpui_kit::test]
fn choosing_automatic_then_an_explicit_default_updates_the_hub(cx: &mut TestAppContext) {
    let work = added("acc-1", "Work", 30 * DAY_MS);
    let work_id = work.id.clone();
    let hub = holding_logins(vec![work]);
    let (hub, mut ui) = in_agents_of(cx, hub);
    let automatic =
        |ui: &Ui<'_>| ui.view().records().hub_settings().unwrap().account_defaults.as_ref().unwrap()[0].automatic;
    ui.click("preferences");

    ui.click("account-default-claude");
    ui.click_menu_item("Automatic, Most to spare");

    ui.wait("Automatic", |ui| automatic(ui));
    // The record can come before the answer to the request, until which the picker stays off.
    ui.wait("the picker to come on", |ui| ui.on("account-default-claude"));

    ui.click("account-default-claude");
    ui.click_menu_item("Work");

    ui.wait("Work again", |ui| !automatic(ui));
    assert_eq!(hub.hub_settings().account_defaults.unwrap()[0].account, work_id);
}

#[gpui_kit::test]
fn reserving_part_of_a_week_waits_for_save_then_the_hub_and_the_app_have_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let work = connected(&hub, "Work", TOKEN);
    let mut ui = in_agents(cx, &hub);

    ui.click("reserve");
    ui.wait("the panel", |ui| ui.has("reserve-panel"));
    ui.click("reserve-25");
    ui.wait_for_commands();
    assert_eq!(the_hubs(&hub)[0].reserve, None, "nothing is saved until Save");
    ui.click("submit");

    ui.wait("the reserve", |ui| record(ui, &work).is_some_and(|account| account.reserve == Reserve::new(25)));
    assert_eq!(the_hubs(&hub)[0].reserve, Reserve::new(25));
    ui.wait("the panel to go", |ui| !ui.has("reserve-panel"));
    ui.click("reserve");
    ui.wait("the panel again", |ui| ui.has("reserve-panel"));
    ui.click("reserve-0");
    ui.click("submit");
    ui.wait("none reserved", |ui| record(ui, &work).is_some_and(|account| account.reserve.is_none()));
}

#[gpui_kit::test]
fn a_login_connected_here_is_listed_under_hub_logins_its_token_the_hubs_alone_and_a_refused_one_says_why(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::new();
    let (client_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source);
    to_agents(&mut ui);
    assert!(!ui.has("renew"));

    ui.click("accounts-connect");
    ui.paste_text("a made-up token");
    assert!(ui.off("submit"), "it needs a name too");
    ui.click("accounts-name");
    ui.paste_text("Build machines");
    ui.click("submit");
    ui.wait("the refusal of what isn't a token", |ui| ui.has("accounts-refused"));
    assert!(ui.has("accounts-panel"), "what isn't a token: it stays open, to paste the token again");
    assert_eq!(
        typed_where_the_cursor_is(&mut ui).as_deref(),
        Some(""),
        "what isn't a token: the token's field has the cursor, empty"
    );
    assert!(ui.off("submit"), "what isn't a token: Connect is off with the field empty");
    assert!(ui.view().records().accounts().next().is_none(), "what isn't a token: nothing was connected");

    // By Enter, since the panel, grown by what the hub said, reaches below the window here, and the page doesn't
    // scroll it into sight again.
    ui.paste_text(TOKEN);
    ui.press("enter");

    ui.wait("the account", |ui| called(ui, "Build machines").is_some() && !ui.has("accounts-panel"));
    let account = called(&ui, "Build machines").unwrap();
    assert_eq!(account.login_agent, Some(AgentKind::Claude));
    assert!(account.held_login.is_some());
    assert!(ui.has(id("account", &account.id)), "it's listed");
    assert!(ui.has("renew"));
    assert_eq!(files_holding(client_dir.path(), TOKEN, ""), Vec::<PathBuf>::new(), "nothing else has it");
    assert_eq!(hub.accounts().secrets_holding(TOKEN), 1, "only the hub's logins do");

    ui.click("accounts-connect");
    ui.paste_text(TOKEN);
    ui.click("accounts-name");
    ui.paste_text("Home");
    ui.click("submit");

    ui.wait("the refusal of a token connected already", |ui| ui.has("accounts-refused"));
    assert_eq!(
        refused(&mut ui),
        "This token is connected already, under another name.",
        "connected already: the panel says so"
    );
    let accounts = the_hubs(&hub);
    assert_eq!(accounts.iter().map(|account| &account.id).collect::<Vec<_>>(), [&account.id]);
    assert_eq!(accounts[0].name.as_deref(), Some("Build machines"), "connected already: it isn't renamed");
}

#[gpui_kit::test]
fn renewing_puts_a_new_token_in_place_of_the_accounts_old_one_and_then_the_keys_still_reach_settings(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::new();
    let account = connected(&hub, "Work", TOKEN);
    let mut ui = in_agents(cx, &hub);

    ui.click("renew");
    assert!(!ui.has("accounts-name"), "the account keeps its name");
    ui.paste_text("another-made-up-token");
    ui.press("enter");

    ui.wait("the new login", |ui| !ui.has("accounts-panel"));
    assert_eq!(hub.accounts().secrets_holding("another-made-up-token"), 1);
    assert_eq!(hub.accounts().secrets_holding(TOKEN), 0, "the old one is forgotten");
    let accounts = the_hubs(&hub);
    assert_eq!(accounts.iter().map(|account| &account.id).collect::<Vec<_>>(), [&account], "it's the same account");
    assert_eq!(accounts[0].name.as_deref(), Some("Work"));

    ui.press("escape");

    assert!(!settings_showing(&mut ui), "once the panel goes, Escape goes back");
}

#[gpui_kit::test]
fn disconnecting_asks_first_and_leaves_the_account_to_connect_again(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let account = connected(&hub, "Work", TOKEN);
    let mut ui = in_agents(cx, &hub);

    ui.click("disconnect");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("disconnect-agent-account-keep");
    ui.wait_for_commands();
    assert!(the_hubs(&hub)[0].held_login.is_some(), "nothing is forgotten without asking");

    ui.click("disconnect");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("disconnect-agent-account-act");

    ui.wait("it disconnected", |ui| record(ui, &account).is_some_and(|account| account.held_login.is_none()));
    assert_eq!(the_hubs(&hub)[0].held_login, None);
    assert!(says(&mut ui, &account).contains("Disconnected"));
    assert!(ui.labelled("Disconnect").is_empty(), "with nothing to disconnect");
    ui.click("renew");
    assert!(!ui.has("accounts-name"), "the account keeps its name");
    ui.paste_text("another-made-up-token");
    ui.press("enter");

    ui.wait("the login again", |ui| record(ui, &account).is_some_and(|account| account.held_login.is_some()));
    let accounts = the_hubs(&hub);
    assert_eq!(accounts.iter().map(|account| &account.id).collect::<Vec<_>>(), [&account], "it's the same account");
    assert!(accounts[0].held_login.is_some());
}

fn refused(ui: &mut Ui<'_>) -> String {
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| window.find("accounts-refused").label().unwrap().to_string()).unwrap()
}

/// The refusal of a cancelled panel's token comes while a second panel waits.
#[gpui_kit::test]
fn what_the_hub_answers_a_panel_that_went_lands_on_no_other(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut ui = in_agents(cx, &hub);

    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            let connect = |window: &mut _, token: &str, name: &str, cx: &mut _| {
                click(window, "accounts-connect", cx);
                window.input(token, cx);
                click(window, "accounts-name", cx);
                window.input(name, cx);
                click(window, "submit", cx);
            };
            connect(window, "a made-up token", "First", cx);
            click(window, "cancel", cx);
            connect(window, TOKEN, "Second", cx);
        })
        .unwrap();

    ui.wait_for_commands();
    ui.wait("the second", |ui| called(ui, "Second").is_some());
    assert!(!ui.has("accounts-panel"), "the second's panel went as it connected");
    assert!(!ui.has("accounts-refused"));
    assert_eq!(the_hubs(&hub).len(), 1, "and the first was refused");
}

#[gpui_kit::test]
fn a_lost_reserve_reply_shows_the_uncertainty_and_allows_an_explicit_retry(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let work = connected(&hub, "Work", TOKEN);
    let method = "AgentAccounts.set_reserve";
    hub.wire().lose_next_seven_reply(method);
    let mut ui = in_agents(cx, &hub);
    ui.click("reserve");
    ui.click("reserve-25");
    ui.click("submit");

    ui.wait("the saved reserve and the warning", |ui| {
        ui.has("accounts-refused") && record(ui, &work).is_some_and(|row| row.reserve == Reserve::new(25))
    });
    assert_eq!(refused(&mut ui), "Couldn't confirm the change. Check the current setting before trying again.");
    assert_eq!(hub.asked().count(method), 1);
    ui.click("submit");
    ui.wait("the panel to close", |ui| !ui.has("reserve-panel"));
    assert_eq!(hub.asked().count(method), 2);
}

#[gpui_kit::test]
fn a_refused_default_shows_the_hubs_reason_and_keeps_the_previous_choice(cx: &mut TestAppContext) {
    use protocol::client::accounts::ChoiceOutcome;

    let hub = holding_logins(vec![added("one", "Work", 30 * DAY_MS), added("two", "Personal", 30 * DAY_MS)]);
    let why = "no account two";
    hub.wire().respond_seven("AgentAccounts.set_default", ChoiceOutcome::Missing(why.into()));
    let mut ui = in_agents(cx, &hub);
    ui.click("preferences");
    ui.pick_item("account-default-claude", "Personal");

    ui.wait("the refusal", |ui| ui.has("accounts-refused"));
    assert_eq!(refused(&mut ui), format!("Couldn't change the default: {why}"));
    assert_eq!(ui.label("account-default-claude").as_deref(), Some("Work"));
}
