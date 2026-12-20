#![cfg(test)]

use gpui_kit::{BackGesturePhase, Edges, ElementId, TestAppContext, px};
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
