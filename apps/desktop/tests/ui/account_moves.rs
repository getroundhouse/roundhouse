//! Every token is plainly made up.

#![cfg(test)]

use client_core::Connection;
use gpui_kit::{AppContext as _, ElementId, TestAppContext};
use protocol::capability::Report;
use protocol::client::accounts::{AgentAccountsClient, Choice, ChoiceOutcome};
use protocol::client::chat_controls::ChatStatus;
use protocol::event::{EventBody, ExitReason};
use protocol::fixtures::limits::share;
use protocol::model::limits::A_WEEK;
use protocol::model::{AccountId, AccountSource, AgentKind, ContextUsage, LoginToken, Reserve};
use test_hub::{TestHub, Turn};

use crate::support::{MENU, Ui, open_on_the_chat};

/// The start of 2100, in milliseconds, so the limit hasn't reset whenever a test runs.
const RESETS_AT_MS: i64 = 4_102_444_800_000;

fn connected(client: &Connection, name: &str, token: &str) -> AccountId {
    client.account_connect(AgentKind::Claude, name, LoginToken::new(token), None).unwrap().id
}

fn script_account_turns(hub: &TestHub) {
    hub.on_prompt(|mut turn| async move {
        if turn.spec().login.as_ref().is_some_and(|login| login.token.as_str() == "work-token") {
            let limits = vec![share(A_WEEK, 4, RESETS_AT_MS)];
            turn.report(Report::AccountLimits { limits, complete: false, gone: Vec::new() });
        }
        let context = ContextUsage {
            used_tokens: 16_000,
            max_tokens: 200_000,
            model_tokens: Some(1_000_000),
            max_set_by: None,
            parts: Vec::new(),
        };
        turn.report(Report::Context { context });
        turn.say(turn.text().strip_prefix("say:").unwrap_or(turn.text()).to_string());
    });
}

/// Work is the default, being added first, so the chat is on it. Its agent heard of Work's limits, so they have bars.
fn under_work(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, AccountId, AccountId) {
    let hub = TestHub::scripted();
    script_account_turns(&hub);
    let client = hub.connect("test").unwrap();
    let work = connected(&client, "Work", "work-token");
    let personal = connected(&client, "Personal", "personal-token");
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.paste_text("say:hello");
    ui.press("enter");
    ui.wait_idle_with("the turn to finish", |text| text.contains("hello"));
    // The context observation can arrive after the bars.
    ui.wait("the limits' bars and the context ring", |ui| ui.has("usage") && ui.has("context"));
    (hub, ui, work, personal)
}

fn on(ui: &Ui<'_>) -> Option<AccountId> {
    let pane = ui.pane()?;
    ui.cx.read_entity(&pane, |pane, _| {
        let account = &pane.chat()?.controls.agent.account;
        account.id.clone().filter(|_| account.source == Some(AccountSource::Hub))
    })
}

fn named(ui: &Ui<'_>) -> Option<AccountId> {
    let pane = ui.pane()?;
    ui.cx.read_entity(&pane, |pane, _| pane.chat().and_then(|chat| chat.controls.agent.account.id.clone()))
}

/// The card of `slot`, the bars or the ring, says whose account it is.
fn open_the_menu(ui: &mut Ui<'_>, slot: &str) {
    ui.hover(slot.to_string());
    ui.wait_out_a_tooltip();
    ui.click("account-move");
    ui.wait("the menu", |ui| ui.visible(MENU));
}

#[gpui_kit::test]
fn moving_a_chat_whose_agent_is_working_asks_first_and_moves_it_only_if_told_to(cx: &mut TestAppContext) {
    let (hub, mut ui, work, personal) = under_work(cx);
    hub.hold_turn();
    ui.paste_text("hang");
    ui.press("enter");
    ui.wait("the agent to start working", |ui| ui.agent_works());

    open_the_menu(&mut ui, "usage");
    ui.click_menu_item("Personal");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("move-chat-keep");
    ui.frame();
    open_the_menu(&mut ui, "usage");
    ui.click_menu_item("Personal");
    ui.wait("the question again", |ui| ui.asked().is_some());
    // The hub refused this move as needing force, so the first answer moved nothing.
    let kept = (on(&ui), ui.chat_status());
    ui.click("move-chat-act");
    ui.wait("the chat to move", |ui| on(ui).as_ref() == Some(&personal));
    ui.wait("its agent to stop", |ui| ui.chat_status() != Some(ChatStatus::Working));

    assert_eq!(kept, (Some(work), Some(ChatStatus::Working)), "kept working, and not moved");
}

/// Personal is disconnected meanwhile, which the chat says until it's moved back.
#[gpui_kit::test]
fn the_menu_beside_whose_account_it_is_moves_the_chat_and_back_and_a_lost_login_says_so_until_then(
    cx: &mut TestAppContext,
) {
    let (hub, mut ui, work, personal) = under_work(cx);
    let client = hub.connect("test").unwrap();
    let before = on(&ui);
    open_the_menu(&mut ui, "usage");
    // The menu is drawn outside the card, so with the pointer on it, only the menu keeps the card open.
    ui.hover(MENU);
    ui.wait_out_a_tooltip();
    let held = ui.visible("usage-card") && ui.visible(MENU);
    ui.click_menu_item("Personal");
    ui.wait("the chat to move", |ui| on(ui).as_ref() == Some(&personal));
    let moved_names = named(&ui);
    // Nothing has been heard of Personal's limits, so there are no bars, and the ring's card says whose it is.
    ui.wait("the bars to go", |ui| !ui.has("usage"));
    client.account_disconnect(&personal).unwrap();

    ui.paste_text("say:blocked");
    ui.press("enter");
    ui.wait("the agent not to start", |ui| ui.events().iter().any(|e| failed_to_start(&e.body)));
    let said = ui.events().into_iter().find(|e| failed_to_start(&e.body)).map(|e| e.body);
    open_the_menu(&mut ui, "context");
    let menu = ElementId::Name(MENU.into());
    let listed = ui.labelled("Personal").iter().any(|item| item.path().contains(&menu));
    // Work's row says how much of its week is left, as the scripted agent reported it.
    ui.click_menu_item("Work, 96% of 7d");
    ui.wait("the chat to move back", |ui| on(ui).as_ref() == Some(&work));
    let account = hub.controls(&ui.active_chat()).agent.account;
    ui.paste_text("say:unblocked");
    ui.press("enter");
    ui.wait_idle_with("a turn under Work", |text| text.contains("unblocked"));
    ui.wait("Work's bars", |ui| ui.has("usage"));
    ui.hover("usage".to_string());
    ui.wait_out_a_tooltip();
    ui.wait("the card", |ui| ui.visible("usage-card"));
    let nowhere_to_go = !ui.has("account-move");

    assert_eq!(before.as_ref(), Some(&work), "its first turn put it on the default");
    assert!(held, "the card and its menu stayed open with the pointer on the menu");
    assert_eq!(moved_names, Some(personal), "the chat names the account it was moved to");
    assert_eq!(
        (account.source, account.id),
        (Some(AccountSource::Hub), Some(work)),
        "moved back, the hub has it as the app shows it"
    );
    assert!(listed, "the menu still says which account the chat is on, though it can't be chosen");
    let Some(EventBody::AgentExited { stderr_tail, .. }) = said else { panic!("{said:?}") };
    assert!(stderr_tail.iter().any(|line| line.contains("Personal needs a login")), "{stderr_tail:?}");
    assert!(nowhere_to_go, "no Move with no other login that works");
}

fn failed_to_start(body: &EventBody) -> bool {
    matches!(body, EventBody::AgentExited { reason: ExitReason::StartFailed, .. })
}

/// Automatic finds no account to spare for it.
#[gpui_kit::test]
fn a_chat_with_no_account_to_spare_says_so_until_its_started_on_one(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    script_account_turns(&hub);
    let client = hub.connector_with_seven()(&"test".into()).unwrap();
    let work = connected(&client, "Work", "work-token");
    for account in [&work, &connected(&client, "Personal", "personal-token")] {
        let percent = Some(Reserve::ALL.percent());
        let kept = client.send(|api: AgentAccountsClient| api.set_reserve(account.clone(), percent)).wait();
        assert_eq!(kept, Ok(ChoiceOutcome::Saved));
    }
    let automatic = |api: AgentAccountsClient| api.set_default(AgentKind::Claude, Choice::Automatic);
    assert_eq!(client.send(automatic).wait(), Ok(ChoiceOutcome::Saved));
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.paste_text("say:hello");
    ui.press("enter");
    let start_on_work = format!("start-on-{work}");

    ui.wait("the card", |ui| ui.has(start_on_work.clone()));
    assert_eq!(on(&ui), None);
    ui.click(start_on_work.clone());
    ui.wait("the chat to be on Work", |ui| on(ui).as_ref() == Some(&work));
    ui.wait("the card to go", |ui| !ui.has(start_on_work.clone()));
    ui.paste_text("say:again");
    ui.press("enter");
    ui.wait_idle_with("a turn under Work", |text| text.contains("again"));
}

#[gpui_kit::test]
fn tab_reaches_move_in_reserve_and_escape_closes_the_menu_then_the_card(cx: &mut TestAppContext) {
    let (hub, mut ui, work, personal) = under_work(cx);
    let client = hub.connector_with_seven()(&"test".into()).unwrap();
    let kept = client.send(|api: AgentAccountsClient| api.set_reserve(work, Some(Reserve::ALL.percent()))).wait();
    assert_eq!(kept, Ok(ChoiceOutcome::Saved));
    assert!((0..40).any(|_| {
        ui.press("tab");
        ui.visible("usage-card")
    }));
    ui.wait("the week in reserve", |ui| {
        ui.label(("limit", 0usize)).is_some_and(|label| label.contains("using the 100% reserved"))
    });
    ui.press("tab");
    ui.press("enter");
    ui.wait("the Move menu", |ui| ui.visible(MENU));
    ui.press("escape");
    assert!(ui.visible("usage-card") && !ui.visible(MENU));
    ui.press("escape");
    assert!(!ui.has("usage-card"));
    open_the_menu(&mut ui, "usage");
    ui.click_menu_item("Personal");
    ui.wait("the other account without limits", |ui| on(ui).as_ref() == Some(&personal) && !ui.has("usage"));
}
