#![cfg(test)]

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::capability::Report;
use protocol::client::chat_controls::ChatStatus;
use protocol::event::EventBody;
use protocol::fixtures::limits::share;
use protocol::fixtures::{account, observed};
use protocol::model::limits::{A_WEEK, Amount, Covers, FIVE_HOURS, Limit, Standing};
use protocol::model::{AccountIdentity, AskingToCompact, ContextUsage, MaxSetBy, ModelName, Seq};
use test_hub::events::{first_turn, replied, text, user_prompt};
use test_hub::{SUBMIT, TestHub, Turn};

use crate::support::{Ui, one_chat, open_on_the_chat, scripted_workspace};

fn context(ui: &Ui<'_>) -> Option<ContextUsage> {
    let pane = ui.pane()?;
    let chat = ui.cx.read_entity(&pane, |pane, _| pane.chat().cloned())?;
    ui.view().records().context(&chat.id).cloned()
}

fn ring_says(ui: &mut Ui<'_>, said: &str) -> bool {
    ui.labelled(said).iter().any(|ring| ring.path().last().is_some_and(|id| *id == "context".into()))
}

fn after_a_turn(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let (hub, mut ui) = scripted_workspace(cx);
    hub.queue_turn(|mut turn| async move {
        turn.report(Report::Context {
            context: ContextUsage {
                used_tokens: 16_000,
                max_tokens: 200_000,
                model_tokens: None,
                max_set_by: None,
                parts: Vec::new(),
            },
        });
        turn.say("hello");
    });
    ui.paste_text("say:hello");
    ui.press("enter");
    ui.wait_idle_with("the turn to finish", |text| text.contains("hello"));
    ui.wait("the ring", |ui| ui.has("context"));
    (hub, ui)
}

/// Nothing in the app asks for either, so the bars come even while another app is in front.
#[gpui_kit::test]
fn the_ring_and_the_limits_bars_follow_what_the_agent_says_even_while_another_app_is_in_front(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let account = account("claude-0000000000000001");
    let account_id = account.id.clone();
    hub.accounts().add(&account);
    hub.set_agent(&chat, |s| s.account.id = Some(account_id.clone()));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    assert!(!ui.has("context"), "a chat whose agent has said nothing has no ring");
    ui.send_to_back();

    let week = Limit { resets_at_ms: None, ..share(A_WEEK, 4, 0) };
    let usage = |used_tokens| ContextUsage {
        used_tokens,
        max_tokens: 200_000,
        model_tokens: None,
        max_set_by: None,
        parts: Vec::new(),
    };
    hub.hear_limits(account_id, vec![week]);
    hub.observe(observed::context(chat.clone(), usage(16_000)));

    ui.wait("the limits' bars", |ui| ui.has("usage"));
    assert!(
        ui.labelled("Claude usage 96% left")
            .iter()
            .any(|bars| bars.path().last().is_some_and(|id| *id == "usage".into()))
    );
    ui.wait("the agent to say how full its context is", |ui| context(ui).is_some_and(|c| c.used_tokens == 16_000));
    assert!(ring_says(&mut ui, "Context 8.0% used"));
    ui.bring_to_front();
    hub.observe(observed::context(chat, usage(17_000)));
    ui.wait("the ring to follow", |ui| ring_says(ui, "Context 8.5% used"));
}

/// Without the chat's model, the bars would be the group with the least of its week left.
#[gpui_kit::test]
fn a_chats_bars_are_the_limits_its_model_spends_from_whichever_group_has_less_left(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let account = account("claude-0000000000000001");
    let account_id = account.id.clone();
    hub.accounts().add(&account);
    let model = ModelName::named("made-up-large");
    hub.set_agent(&chat, |s| (s.account.id, s.selection.model) = (Some(account_id.clone()), model.clone()));
    let of = |id: &str, group: &str, models: &[&ModelName], window_minutes, used_percent| Limit {
        id: id.into(),
        label: Some(group.to_string()),
        group: Some(group.to_string()),
        covers: Covers::Models { models: models.iter().copied().cloned().collect() },
        resets_at_ms: None,
        ..share(window_minutes, used_percent, 0)
    };
    let small = ModelName::named("made-up-small");
    hub.hear_limits(
        account_id,
        vec![
            of("small-5h", "Small models", &[&small], FIVE_HOURS, 70),
            of("large-5h", "Large models", &[&model], FIVE_HOURS, 20),
            of("small-week", "Small models", &[&small], A_WEEK, 80),
            of("large-week", "Large models", &[&model], A_WEEK, 10),
            Limit {
                id: "credits".into(),
                label: Some("Credits".to_string()),
                amount: Amount::Balance { left: "1,250".to_string(), used_percent: None },
                window_minutes: None,
                resets_at_ms: None,
                standing: Standing::Other,
                ..share(A_WEEK, 0, 0)
            },
        ],
    );
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    ui.wait("the limits' bars", |ui| ui.has("usage"));
    assert!(!ui.labelled("Claude usage 80% left").is_empty(), "the least left of its group's two");
    ui.hover("usage");
    ui.wait_out_a_tooltip();
    let said = |ui: &mut Ui<'_>, said: &str| !ui.labelled(said).is_empty();
    assert!(said(&mut ui, "Large models, Weekly limit, 90% left"), "its group's week in full, under the group");
    assert!(said(&mut ui, "Large models, 5-hour limit, 80% left"));
    assert!(said(&mut ui, "Small models, Weekly limit, 20% left"), "the other group's, a line each");
    assert!(said(&mut ui, "Small models, 5-hour limit, 30% left"));
    assert!(said(&mut ui, "Credits, 1,250"), "a balance, which has no bar");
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

/// What follows `/compact` is what to keep. While the agent is on a turn, one waits in the queue for the turn to end,
/// the button is off once it does, and another typed adds none.
#[gpui_kit::test]
fn the_cards_button_and_typing_compact_ask_the_agent_to_compact_and_mid_turn_only_one_is_queued(
    cx: &mut TestAppContext,
) {
    let (hub, mut ui) = after_a_turn(cx);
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

    ui.wait("the compaction to end", |ui| ui.chat_status() == Some(ChatStatus::Idle) && !ui.agent_works());
    hub.hold_turn();
    ui.paste_text("hang");
    ui.press("enter");
    ui.wait("the agent to start working", |ui| ui.agent_works());
    let queued = |ui: &Ui<'_>| crate::queue::queued(ui).iter().filter(|queued| queued.compaction.is_some()).count();
    ui.hover("context");
    ui.wait_out_a_tooltip();
    assert_eq!(ui.label("context-compact").as_deref(), Some("Compact"));
    ui.click("context-compact");
    ui.wait("the button's to be queued", |ui| queued(ui) == 1);
    // The card reads the pane's chat controls, which can arrive after the queue.
    let pane = ui.pane().unwrap();
    ui.wait("the chat controls to show the queued compaction", |ui| {
        ui.cx.read_entity(&pane, |p, _| {
            p.chat().is_some_and(|chat| chat.delivery.compacting == AskingToCompact::QueuedAlready)
        })
    });
    ui.hover("context");
    assert!(ui.off("context-compact"), "one is queued");

    let asked = hub.asked();
    let before = asked.count(SUBMIT);
    ui.click("composer");
    ui.input("/compact");
    ui.press("enter");

    ui.wait("what's typed to be asked for", |_| asked.count(SUBMIT) == before + 1);
    ui.wait_for_the_chat_to_settle();
    assert_eq!(ui.composer_text(), "");
    assert_eq!(queued(&ui), 1, "a second would compact what the first just did");
}

/// A fifth of what its model holds, as the agent's settings make it.
fn after_a_turn_on_a_hub(cx: &mut TestAppContext) -> (test_hub::TestHub, Ui<'_>) {
    let events = first_turn(user_prompt("say:hello"), [text("msg-1", "hello"), replied("hello", 2, 0.01)]);
    let (hub, chat) = one_chat(Turn::Idle, events);
    // Shown by any clock, which here is the machine's.
    let week = Limit { resets_at_ms: None, ..share(A_WEEK, 4, 0) };
    let account = account("claude-0000000000000001");
    let ada = AccountIdentity { email: Some("ada@example.com".to_string()), ..AccountIdentity::default() };
    hub.accounts().add(&account);
    hub.observe(observed::identity(account.id.clone(), ada));
    hub.hear_limits(account.id.clone(), vec![week]);
    let context = ContextUsage {
        used_tokens: 16_000,
        max_tokens: 200_000,
        model_tokens: Some(1_000_000),
        max_set_by: Some(MaxSetBy::Settings),
        parts: Vec::new(),
    };
    hub.observe(observed::context(chat.clone(), context));
    hub.set_agent(&chat, |s| s.account.id = Some(account.id.clone()));
    let ui = open_on_the_chat(cx, &hub, &chat);
    (hub, ui)
}

/// The ring's card, which holds a button, goes only once the pointer could have reached it.
#[gpui_kit::test]
fn each_card_shows_once_the_pointer_rests_and_the_rings_says_only_the_context_and_the_limits_whose_they_are(
    cx: &mut TestAppContext,
) {
    let (_hub, mut ui) = after_a_turn_on_a_hub(cx);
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

#[gpui_kit::test]
fn a_reserved_week_drops_out_of_the_open_card_at_reset_without_an_agent_update(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let mut account = account("claude-0000000000000001");
    account.reserve = protocol::model::Reserve::new(25);
    hub.accounts().add(&account);
    hub.set_agent(&chat, |s| s.account.id = Some(account.id.clone()));
    let now = test_hub::NOW_MS;
    let week = share(A_WEEK, 82, now + 60_000);
    let short = share(FIVE_HOURS, 8, now + 300_000);
    hub.hear_limits(account.id, vec![week, short]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the bars", |ui| ui.has("usage"));
    ui.hover("usage");
    ui.wait_out_a_tooltip();
    assert!(ui.has("account"), "even before the agent has named it");
    assert!(!ui.has("account-move"));
    assert!(ui.label(("limit", 0usize)).unwrap().contains("using the 25% reserved"));
    ui.cx.update(|cx| look::hold_still(now + 61_000, cx));
    ui.cx.executor().advance_clock(std::time::Duration::from_secs(61));
    ui.frame();
    assert!(ui.visible("usage-card"));
    assert!(!ui.has(("limit", 1usize)));
    assert!(!ui.has("account"), "the reserve note went away");
    assert!(ui.label(("limit", 0usize)).unwrap().contains("92% left"));
}

#[gpui_kit::test]
fn move_leaves_the_open_reserve_card_when_the_only_other_login_expires(cx: &mut TestAppContext) {
    use protocol::model::{Account, AgentKind, HeldLogin, Reserve};
    let now = test_hub::NOW_MS;
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let work = Account { name: Some("Work".into()), reserve: Reserve::new(25), ..account("claude-0000000000000001") };
    let other = Account {
        name: Some("Personal".into()),
        login_agent: Some(AgentKind::Claude),
        held_login: Some(HeldLogin { connected_at_ms: now - 60_000, ends_at_ms: Some(now + 60_000) }),
        ..account("claude-login-0002")
    };
    hub.accounts().add(&work);
    hub.accounts().add(&other);
    hub.set_agent(&chat, |s| s.account.id = Some(work.id.clone()));
    hub.hear_limits(work.id, vec![share(A_WEEK, 82, now + 300_000)]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the bars", |ui| ui.has("usage"));
    ui.hover("usage");
    ui.wait_out_a_tooltip();
    assert!(ui.has("account-move"));
    ui.cx.update(|cx| look::hold_still(now + 61_000, cx));
    ui.cx.executor().advance_clock(std::time::Duration::from_secs(61));
    ui.frame();
    assert!(ui.visible("usage-card") && !ui.has("account-move"));
}
