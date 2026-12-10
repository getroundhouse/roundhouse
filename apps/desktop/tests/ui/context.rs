#![cfg(test)]

use client_core::fake_hub::events::{first_turn, replied, text, user_prompt};
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::event::EventBody;
use protocol::fixtures::{account, observed};
use protocol::model::{AccountIdentity, ContextUsage, LimitWindow, MaxSetBy, Seq, SessionStatus, UsageLimit};

use crate::support::{Gate, Stack, Ui, one_chat, open_on_the_chat};

fn context(ui: &Ui<'_>) -> Option<ContextUsage> {
    let pane = ui.pane()?;
    let session = ui.cx.read_entity(&pane, |pane, _| pane.session().cloned())?;
    ui.view().records().context(&session).cloned()
}

fn ring_says(ui: &mut Ui<'_>, said: &str) -> bool {
    ui.labelled(said).iter().any(|ring| ring.path().last().is_some_and(|id| *id == "context".into()))
}

fn after_a_turn<'a>(cx: &'a mut TestAppContext, stack: &Stack) -> Ui<'a> {
    let mut ui = Ui::open_with_a_repository(cx, stack);
    ui.new_workspace();
    ui.paste_text("say:hello");
    ui.press("enter");
    ui.wait_idle_with("the turn to finish", |text| text.contains("hello"));
    ui.wait("the ring", |ui| ui.has("context"));
    ui
}

/// Nothing in the app asks for either, so the bars come even while another app is in front.
#[gpui_kit::test]
fn the_ring_and_the_limits_bars_follow_what_the_agent_says_even_while_another_app_is_in_front(cx: &mut TestAppContext) {
    let (mut world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let account = account("claude-0000000000000001");
    let account_id = account.id.clone();
    world.accounts.push(account);
    world.sessions.last_mut().unwrap().account = Some(account_id.clone());
    let later = world.after();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    assert!(!ui.has("context"), "a chat whose agent has said nothing has no ring");
    ui.send_to_back();

    let week = UsageLimit {
        window: LimitWindow::SevenDays,
        model: None,
        used_percent: 4,
        resets_at_ms: None,
        heard_at_ms: None,
    };
    let usage = |used_tokens| ContextUsage {
        used_tokens,
        max_tokens: 200_000,
        model_tokens: None,
        max_set_by: None,
        parts: Vec::new(),
    };
    let with_rev = |mut obs: protocol::model::Observation, r: protocol::model::Rev| {
        match &mut obs {
            protocol::model::Observation::AccountLimits { rev, .. }
            | protocol::model::Observation::SessionContext { rev, .. } => *rev = r,
            _ => unreachable!(),
        }
        obs
    };
    let feed = ui.view().feed().unwrap();
    feed.take_observation(with_rev(observed::limits(account_id, vec![week]), later));
    feed.take_observation(with_rev(observed::context(chat.clone(), usage(16_000)), later));

    ui.wait("the limits' bars", |ui| ui.has("usage"));
    assert!(
        ui.labelled("Claude usage 96% left")
            .iter()
            .any(|bars| bars.path().last().is_some_and(|id| *id == "usage".into()))
    );
    ui.wait("the agent to say how full its context is", |ui| context(ui).is_some_and(|c| c.used_tokens == 16_000));
    assert!(ring_says(&mut ui, "Context 8.0% used"));
    ui.bring_to_front();
    let next = protocol::model::Rev::new(later.get() + 1);
    ui.view().feed().unwrap().take_observation(with_rev(observed::context(chat, usage(17_000)), next));
    ui.wait("the ring to follow", |ui| ring_says(ui, "Context 8.5% used"));
}

fn compacted(ui: &Ui<'_>, keeping: Option<&str>) -> bool {
    let events = ui.events();
    let asked = events
        .iter()
        .find(|e| matches!(&e.body, EventBody::CompactionAsked { keeping: k, .. } if k.as_deref() == keeping));
    asked.is_some_and(|asked| {
        events
            .iter()
            .any(|e| matches!(e.body, EventBody::AgentCompacted { asked: Some(named), .. } if named == asked.seq))
    })
}

/// What follows `/compact` is what to keep. While the agent is on a turn, the button and what's typed each wait in the
/// queue for the turn to end, and the button is off once one does.
#[gpui_kit::test]
fn the_cards_button_and_typing_compact_ask_the_agent_to_compact_and_mid_turn_each_queues_it(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = after_a_turn(cx, &stack);
    ui.hover("context");
    ui.wait_out_a_tooltip();
    assert!(ui.on("context-compact"));

    // The card waits for the pointer to cross to it.
    ui.click("context-compact");

    ui.wait("the agent to compact, as the button asked", |ui| compacted(ui, None));
    let seq = ui.events().iter().find(|e| matches!(e.body, EventBody::AgentCompacted { .. })).map(|e| e.seq).unwrap();
    let rule = format!("compaction/event/{seq}/0");
    ui.wait("the chat to draw it", |ui| ui.has(gpui_kit::SharedString::from(rule.clone())));

    ui.click("composer");
    ui.input("/compact Keep the greeting");
    ui.press("enter");

    ui.wait("the agent to compact, as typed", |ui| compacted(ui, Some("Keep the greeting")));
    assert_eq!(ui.composer_text(), "");
    let typed = ui.events().iter().any(|e| matches!(e.body, EventBody::UserPrompt { .. } if e.seq > Seq::new(2)));
    assert!(!typed, "it isn't a prompt");

    let done = Gate::new(&stack, "done");
    ui.paste_text(&format!("hang-until:{done}"));
    ui.press("enter");
    ui.wait("the agent to start working", |ui| ui.session_status() == Some(SessionStatus::Running));
    let queued = |ui: &Ui<'_>| crate::queue::queued(ui).iter().filter(|queued| queued.compaction.is_some()).count();
    ui.hover("context");
    ui.wait_out_a_tooltip();
    assert_eq!(ui.label("context-compact").as_deref(), Some("Compact"));
    ui.click("context-compact");
    ui.wait("the button's to be queued", |ui| queued(ui) == 1);
    ui.hover("context");
    assert!(ui.off("context-compact"), "one is queued");

    ui.click("composer");
    ui.input("/compact");
    ui.press("enter");

    ui.wait("what's typed to be queued too", |ui| queued(ui) == 2);
    assert_eq!(ui.composer_text(), "");
}

/// A fifth of what its model holds, as the agent's settings make it.
fn after_a_turn_on_a_fake_hub(cx: &mut TestAppContext) -> (crate::support::FakeHub, Ui<'_>) {
    let events = first_turn(user_prompt("say:hello"), [text("msg-1", "hello"), replied("hello", 2, 0.01)]);
    let (mut world, chat) = one_chat(SessionStatus::Idle, events);
    let week = UsageLimit {
        window: LimitWindow::SevenDays,
        model: None,
        used_percent: 4,
        // Shown by any clock, which here is the machine's.
        resets_at_ms: None,
        heard_at_ms: None,
    };
    let account = account("claude-0000000000000001");
    let ada = AccountIdentity { email: Some("ada@example.com".to_string()), ..AccountIdentity::default() };
    world.observe(observed::identity(account.id.clone(), ada));
    world.observe(observed::limits(account.id.clone(), vec![week]));
    let context = ContextUsage {
        used_tokens: 16_000,
        max_tokens: 200_000,
        model_tokens: Some(1_000_000),
        max_set_by: Some(MaxSetBy::Settings),
        parts: Vec::new(),
    };
    world.observe(observed::context(chat.clone(), context));
    world.sessions.last_mut().unwrap().account = Some(account.id.clone());
    world.accounts.push(account);
    open_on_the_chat(cx, world, &chat)
}

/// The ring's card, which holds a button, goes only once the pointer could have reached it.
#[gpui_kit::test]
fn each_card_shows_once_the_pointer_rests_and_the_rings_says_only_the_context_and_the_limits_whose_they_are(
    cx: &mut TestAppContext,
) {
    let (_fake, mut ui) = after_a_turn_on_a_fake_hub(cx);
    // The account's record says the limit, so the bars come without the pointer going near them.
    ui.wait("the ring and the limits' bars", |ui| ui.has("context") && ui.has("usage"));

    ui.hover("context");
    assert!(!ui.has("context-card"), "passing over the ring shows nothing");
    ui.wait_out_a_tooltip();
    assert!(ui.visible("context-card"), "resting on it does");
    assert!(ui.has("context-capped"), "the ring's card says what capped the context");
    assert!(!ui.has("account"), "the limits' card says whose account it is");
    assert!(!ui.has("usage-card"), "the ring's card is only the context");

    // It holds a button, so it waits for the pointer to cross to it.
    ui.hover("new-tab");
    assert!(ui.visible("context-card"), "the pointer could still be on its way");
    ui.wait_out_a_tooltip();
    ui.wait("the ring's card to go", |ui| !ui.has("context-card"));

    ui.hover("usage");
    ui.wait_out_a_tooltip();
    assert!(ui.visible("usage-card"), "resting on the bars shows their card");
    assert!(ui.visible("account"), "which says whose account it is");
}
