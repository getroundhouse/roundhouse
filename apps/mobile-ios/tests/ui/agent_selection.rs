#![cfg(test)]

use gpui_kit::{AppContext as _, BackGesturePhase, Edges, ElementId, TestAppContext, px};
use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::chat_controls::{ChatControlsClient, ModelPick};
use protocol::client::chats::ChatRefusal;
use protocol::model::{AgentKind, ChatId, Rev};
use test_hub::{TestHub, Turn};

use crate::support::{Phone, a_workspace};

fn every_agent() -> TestHub {
    TestHub::builder().adapters_with_static_claude(agents::offers()).build()
}

/// In each repository the hub has, so a Codex chat there has a model to start on.
fn offer_codex_models(hub: &TestHub) {
    let second = protocol::fixtures::offer("meadow", "Meadow", &[Effort::Low, Effort::High], Effort::Low);
    let offer = protocol::fixtures::offer("gpt-6-luna", "GPT-6 Luna", &[Effort::Xhigh], Effort::Xhigh);
    hub.offer_models(AgentKind::Codex, &ModelCatalog { offered: vec![offer, second], default_model: None });
}

#[gpui_kit::test]
fn a_hub_with_several_agents_offers_a_new_chat_with_each_and_the_first_chat_keeps_its_agent(cx: &mut TestAppContext) {
    let hub = every_agent();
    let workspace = a_workspace(&hub);
    offer_codex_models(&hub);
    hub.wire().omit_model_records();
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let first = phone.chat_shown().unwrap();

    phone.tap("chats");
    phone.choose("New Codex chat");

    phone.wait("the Codex chat", |phone| {
        phone
            .shown_record()
            .is_some_and(|chat| chat.id != first && chat.controls.agent.selection.agent == AgentKind::Codex)
    });
    phone.wait("the dynamic picker", |phone| phone.has("model-picker") && !phone.has("load-models"));
    phone.type_into("composer", "review");
    pick_before_sending(&hub, &mut phone, "Meadow", true);
    phone.wait("Meadow and its default effort", |phone| {
        phone.send_enabled()
            && phone.shown_record().is_some_and(|chat| {
                chat.controls.composer.selection.model.as_str() == "meadow"
                    && chat.controls.composer.selection.effort == Effort::Low
            })
    });
    pick_before_sending(&hub, &mut phone, "High", false);
    phone.wait("the new effort", |phone| {
        phone.send_enabled()
            && phone.shown_record().is_some_and(|chat| chat.controls.composer.selection.effort == Effort::High)
    });
    assert_eq!(phone.shown_record().unwrap().controls.agent.selection.model.as_str(), "gpt-6-luna");
    hub.agent();
    phone.tap("send");
    phone.wait("Meadow on the next turn", |phone| {
        phone.shown_record().is_some_and(|chat| {
            chat.controls.agent.selection.model.as_str() == "meadow"
                && chat.controls.agent.selection.effort == Effort::High
        })
    });
    assert_eq!(hub.controls(&first).agent.selection.agent, AgentKind::Claude, "the first chat is still Claude's");
}

/// Apply the captured command separately so either the receipt or the updated controls can reach the phone first.
fn pick_before_sending(hub: &TestHub, phone: &mut Phone<'_>, label: &str, reply_first: bool) {
    const PICK: &str = "ChatControls.choose_model";
    let id = phone.chat_shown().unwrap();
    let next = Rev::new(hub.controls(&id).rev.get() + 1);
    let reply = hub.wire().hold_seven_replies(PICK, Ok::<_, ChatRefusal>(next));
    phone.tap("model-picker");
    phone.choose(label);
    phone.wait("the model command", |_| reply.held() == 1);
    let (chat, pick): (ChatId, ModelPick) = hub.asked().last_input(PICK).unwrap();
    assert_eq!(chat, id);
    let apply = || {
        test_hub::block_on(async {
            let api = ChatControlsClient::new(hub.hub().seven_for_test("other", tokio::runtime::Handle::current()));
            api.choose_model(chat, pick).await.unwrap().unwrap()
        })
    };
    if reply_first {
        reply.let_go();
        phone.wait_for_commands();
        assert!(!phone.send_enabled());
        phone.tap("send");
        assert!(apply() >= next);
    } else {
        let rev = apply();
        phone.wait("the model edit in the controls", |phone| {
            phone.shown_record().is_some_and(|chat| chat.controls.rev >= rev)
        });
        assert!(!phone.send_enabled());
        phone.tap("send");
        reply.let_go();
    }
    assert_eq!(phone.typed(), "review");
    assert!(hub.asked().submitted().is_none());
}

#[gpui_kit::test]
fn turns_plan_mode_on_and_off_from_the_plus_menu(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let chat = phone.chat_shown().unwrap();
    let planning = || hub.controls(&chat).agent.mode.plan;

    let mode = hub.wire().hold_seven_requests("ChatControls.set_mode");
    phone.tap("composer-menu");
    phone.choose("Plan mode");
    phone.wait("the mode request", |_| mode.held() == 1);
    assert!(!phone.send_enabled());
    phone.send("plan this");
    assert_eq!(phone.typed(), "plan this");
    assert!(hub.asked().submitted().is_none());
    mode.let_go();
    // On the phone too, since its menu offers what its record of the chat says, which can come after the hub has it.
    phone.wait("plan mode, as the hub has it", |phone| planning() && phone.has("planning") && phone.send_enabled());
    assert!(phone.has("plan-texture"), "the composer's field is over plan mode's texture");

    phone.tap("composer-menu");
    phone.choose("Plan mode");
    phone.wait("plan mode off again", |phone| !planning() && !phone.has("planning") && phone.send_enabled());
    assert!(!phone.has("plan-texture"), "the texture went with plan mode");
}

#[gpui_kit::test]
fn a_hub_with_several_agents_asks_which_a_new_workspace_starts_with(cx: &mut TestAppContext) {
    let hub = every_agent();
    let project = hub.project("signals");
    offer_codex_models(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.wait("the connection", |phone| phone.is_connected());
    let safe = Edges { left: px(52.0), right: px(18.0), ..Edges::default() };
    phone.cx.update(|cx| mobile::the_safe_area_is(safe, cx));
    phone.tap("new-workspace");
    let row = ElementId::Name(format!("repo-{project}").into());
    phone.wait("the repository", |phone| phone.has(row.clone()));

    phone.tap(row.clone());
    assert!(phone.has("action-sheet"), "it asks which agent");
    let sheet = phone.bounds("action-sheet");
    assert_eq!(sheet.left(), safe.left);
    assert_eq!(sheet.right(), px(402.0) - safe.right);
    assert!(!phone.swipe_back(BackGesturePhase::Committed), "the sheet covers the screen's edge");
    phone.tap("action-sheet-cancel");
    assert!(!phone.has("action-sheet") && hub.workspaces().is_empty(), "cancelling makes nothing");
    assert!(phone.swipe_back(BackGesturePhase::Cancelled));

    phone.tap(row);
    phone.tap("agent-codex");

    phone.wait("the new workspace's chat", |phone| phone.has("composer") && phone.transcript_shown());
    assert_eq!(phone.shown_record().map(|chat| chat.controls.agent.selection.agent), Some(AgentKind::Codex));
}

#[gpui_kit::test]
fn unconfigured_agents_are_hidden_from_new_workspace_and_new_chat_menus(cx: &mut TestAppContext) {
    let hub = every_agent();
    let project = hub.project("signals");
    let workspace_id = hub.workspace(&project, "ledger");
    let workspace = hub.workspace_record(&workspace_id);
    hub.chat(&workspace_id, Turn::Idle, Vec::new());
    offer_codex_models(&hub);
    hub.wire().omit_model_records();
    let mut phone = Phone::open_on(cx, &hub);
    phone.wait("the connection and catalog", |phone| {
        phone.is_connected() && phone.cx.read_entity(&phone.app, |app, _| app.has_catalog())
    });

    // Antigravity is unconfigured, so New Workspace asks between Claude and Codex only.
    phone.tap("new-workspace");
    let row = ElementId::Name(format!("repo-{project}").into());
    phone.wait("the repository", |phone| phone.has(row.clone()));
    phone.tap(row);
    phone.wait("the agent sheet", |phone| phone.has("agent-codex"));
    assert!(phone.has("agent-claude"));
    assert!(!phone.has("agent-antigravity"), "unconfigured Antigravity is omitted");
    phone.tap("action-sheet-cancel");
    phone.tap("back");

    // In chat, the chats menu offers Claude and Codex only.
    phone.open_chat(&workspace);
    phone.tap("chats");
    phone.wait("new chat rows", |phone| phone.has_control("New Codex chat"));
    assert!(phone.has_control("New Claude Code chat"));
    assert!(!phone.has_control("New Antigravity chat"));
}

#[gpui_kit::test]
fn a_single_configured_agent_skips_the_agent_sheet_and_shows_one_new_chat_row(cx: &mut TestAppContext) {
    let hub = every_agent();
    let project = hub.project("signals");
    hub.wire().omit_model_records();
    let mut phone = Phone::open_on(cx, &hub);
    phone.wait("the connection and catalog", |phone| {
        phone.is_connected() && phone.cx.read_entity(&phone.app, |app, _| app.has_catalog())
    });

    phone.tap("new-workspace");
    let row = ElementId::Name(format!("repo-{project}").into());
    phone.wait("the repository", |phone| phone.has(row.clone()));
    phone.tap(row);
    phone.wait("workspace created directly without agent sheet", |phone| {
        phone.has("composer") && phone.transcript_shown()
    });
    assert!(!phone.has("action-sheet"));
    assert_eq!(phone.shown_record().map(|chat| chat.controls.agent.selection.agent), Some(AgentKind::Claude));

    phone.tap("chats");
    phone.wait("single new chat row", |phone| phone.has_control("New chat"));
    assert!(!phone.has_control("New Codex chat"));
    assert!(!phone.has_control("New Antigravity chat"));
}
