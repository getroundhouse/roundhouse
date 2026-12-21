#![cfg(test)]

use gpui_kit::{AppContext as _, BackGesturePhase, Edges, ElementId, TestAppContext, px};
use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::model::AgentKind;
use test_hub::TestHub;

use crate::support::{Phone, a_workspace};

fn every_agent() -> TestHub {
    TestHub::builder().agents(agents::descriptions()).build()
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
    let mut phone = Phone::open_on_seven(cx, &hub);
    phone.open_chat(&workspace);
    let first = phone.chat_shown().unwrap();

    phone.tap("chats");
    phone.choose("New Codex chat");

    phone.wait("the Codex chat", |phone| {
        phone.shown_record().is_some_and(|chat| chat.id != first && chat.agent == AgentKind::Codex)
    });
    phone.wait("the dynamic picker", |phone| phone.has("model-picker") && !phone.has("load-models"));
    phone.tap("model-picker");
    phone.choose("Meadow");
    phone.wait("Meadow and its default effort", |phone| {
        phone.shown_record().is_some_and(|chat| {
            chat.composer_selection().model.as_str() == "meadow" && chat.composer_selection().effort == Effort::Low
        })
    });
    phone.tap("model-picker");
    phone.choose("High");
    phone.wait("the new effort", |phone| {
        phone.shown_record().is_some_and(|chat| chat.composer_selection().effort == Effort::High)
    });
    assert_eq!(phone.shown_record().unwrap().model.as_str(), "gpt-6-luna");
    phone.send("review");
    phone.wait("Meadow on the next turn", |phone| {
        phone.shown_record().is_some_and(|chat| chat.model.as_str() == "meadow" && chat.effort == Effort::High)
    });
    assert_eq!(hub.session(&first).unwrap().agent, AgentKind::Claude, "the first chat is still Claude's");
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
    assert_eq!(phone.shown_record().map(|chat| chat.agent), Some(AgentKind::Codex));
}

#[gpui_kit::test]
fn unconfigured_agents_are_hidden_from_new_workspace_and_new_chat_menus(cx: &mut TestAppContext) {
    let hub = every_agent();
    let project = hub.project("signals");
    let workspace_id = hub.workspace(&project, "ledger");
    let workspace = hub.workspace_record(&workspace_id);
    hub.chat(&workspace_id, protocol::model::SessionStatus::Idle, Vec::new());
    offer_codex_models(&hub);
    hub.wire().omit_model_records();
    let mut phone = Phone::open_on_seven(cx, &hub);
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
    let mut phone = Phone::open_on_seven(cx, &hub);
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
    assert_eq!(phone.shown_record().map(|chat| chat.agent), Some(AgentKind::Claude));

    phone.tap("chats");
    phone.wait("single new chat row", |phone| phone.has_control("New chat"));
    assert!(!phone.has_control("New Codex chat"));
    assert!(!phone.has_control("New Antigravity chat"));
}
