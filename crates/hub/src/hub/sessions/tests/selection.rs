use protocol::capability::conversation::{HistoryItem, Start};
use protocol::capability::settings::{Effort, Speed};
use protocol::client::ErrorCode;
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{AgentKind, AttachmentId, ModelName, Seq, Session};
use protocol::prompt::{ModelSelection, Prompt};

use super::switching::agents;
use crate::hub::stand_in_workers::{TIMEOUT, a_chat, a_turn, opened, the_agent_says};

fn review(chat: &Session) -> Prompt<AttachmentId> {
    let choice = ModelSelection { agent: AgentKind::Codex, effort: Effort::Low, ..ModelSelection::execution(chat) };
    Prompt::new("review").with_selection(choice)
}

#[tokio::test]
async fn a_picker_edit_does_not_move_the_conversation_or_redirect_a_hub_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
    let before = hub.session_get(id.clone()).await.unwrap();
    let picked = hub
        .session_select(protocol::client::sessions::SessionSelect {
            level_id: None,
            speed: None,
            id: id.clone(),
            agent: AgentKind::Codex,
            model: Some(chat.model.clone()),
            effort: Some(Effort::Low),
        })
        .await
        .unwrap();
    assert_eq!(picked.last_seq, before.last_seq);
    assert_eq!(picked.account, before.account);
    assert_eq!(ModelSelection::execution(&picked), ModelSelection::execution(&before));
    assert_eq!(picked.composer_selection().agent, AgentKind::Codex);
    let saved = hub.session_get(id.clone()).await.unwrap();
    assert_eq!(saved.composer, picked.composer);
    let automatic = a_turn(&hub, &asked, id, Prompt::new("notification"), None).await;
    assert_eq!(automatic.agent, chat.agent);
    assert_eq!(automatic.settings.effort, Some(chat.effort));
    let next = a_turn(&hub, &asked, id, Prompt::new("review").with_composer(&saved), None).await;
    assert_eq!(next.agent, AgentKind::Codex);
    assert_eq!(next.settings.effort, Some(Effort::Low));
}

#[tokio::test]
async fn a_steer_cannot_switch_agents_and_a_mixed_queue_hands_off_at_each_turn() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let live = hub.live_session(id).await.unwrap();
    let (seq, _) = hub.session_prompt(id.clone(), None, Prompt::new("plan"), None).await.unwrap();
    live.delivered().await;
    let start = asked.launches(id).pop().unwrap().start;
    the_agent_says(&hub, &asked, id, [opened(&start), EventBody::PromptTaken { prompt: seq }]).await;

    let steer = hub.session_prompt(id.clone(), None, review(&chat), None).await.unwrap_err();
    assert_eq!(steer.code, ErrorCode::Conflict);
    hub.session_queue(id.clone(), "review".into(), review(&chat), None).await.unwrap();
    let back = Prompt::new("finish").with_selection(ModelSelection::execution(&chat));
    hub.session_queue(id.clone(), "back".into(), back, None).await.unwrap();
    let now = hub.session_send_queued(id.clone(), "review".into()).await.unwrap_err();
    assert_eq!(now.code, ErrorCode::Conflict);
    assert_eq!(hub.session_get(id.clone()).await.unwrap().queued.len(), 2);
    assert_eq!(asked.launches(id).len(), 1);
    let end = || [turn_ended(TurnOutcome::Success), EventBody::AgentState { state: AgentRunState::Idle }];
    the_agent_says(&hub, &asked, id, end()).await;
    waiting::task::until(TIMEOUT, "the queued review", || asked.prompts_given(id).len() == 2).await;
    let second = asked.launches(id).pop().unwrap();
    assert_eq!(second.agent, AgentKind::Codex);
    assert_eq!(hub.session_get(id.clone()).await.unwrap().composer, chat.composer);
    assert_eq!(second.settings.effort, Some(Effort::Low));
    let user = |text: &str| HistoryItem::User { text: text.to_owned() };
    assert_eq!(second.start, Start::Handoff { conversation: None, history: vec![user("plan")] });
    let review_seq = asked.prompts_given(id)[1];
    the_agent_says(&hub, &asked, id, [opened(&second.start), EventBody::PromptTaken { prompt: review_seq }]).await;
    the_agent_says(&hub, &asked, id, end()).await;
    waiting::task::until(TIMEOUT, "the return to the first agent", || asked.prompts_given(id).len() == 3).await;

    let third = asked.launches(id).pop().unwrap();
    assert_eq!(third.agent, chat.agent);
    let Start::Handoff { history, .. } = third.start else { panic!() };
    assert_eq!(history, [user("plan"), user("review")]);
    let again = hub.session_prompt(id.clone(), Some("review".into()), review(&chat), None).await.unwrap();
    assert_eq!(again, (review_seq, true));
    assert_eq!(asked.prompts_given(id).len(), 3);
    let events = hub.store.read_events(id, Seq::FIRST, 100, u64::MAX, false).unwrap();
    assert_eq!(events.iter().filter(|e| matches!(e.body, EventBody::AgentChanged { .. })).count(), 2);
    assert!(hub.session_get(id.clone()).await.unwrap().queued.is_empty());
}

#[tokio::test]
async fn a_new_effort_resumes_the_same_conversation_and_a_refusal_leaves_it_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let first = a_turn(&hub, &asked, id, Prompt::new("plan"), None).await;
    let Start::New { conversation: Some(conversation) } = first.start else { panic!() };
    let original = ModelSelection::execution(&chat);
    for choice in [
        ModelSelection { agent: AgentKind::Codex, model: ModelName::named("gone"), ..original.clone() },
        ModelSelection { speed: Speed::Fast, ..original.clone() },
    ] {
        let refused = hub.session_prompt(id.clone(), None, Prompt::new("try").with_selection(choice), None).await;
        assert!(refused.is_err());
        assert!(hub.live_session(id).await.unwrap().agent_running());
        assert_eq!(ModelSelection::execution(&hub.session_get(id.clone()).await.unwrap()), original);
    }

    let adjusted = ModelSelection { effort: Effort::Low, ..original };
    let second = a_turn(&hub, &asked, id, Prompt::new("details").with_selection(adjusted), None).await;
    assert_eq!(second.start, Start::Resume { conversation });
    assert_eq!(second.settings.effort, Some(Effort::Low));
}

#[tokio::test]
async fn removing_the_first_prompt_does_not_switch_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    hub.store.hold_queue(id).unwrap();
    hub.session_queue(id.clone(), "review".into(), review(&chat), None).await.unwrap();
    hub.session_queue(id.clone(), "next".into(), Prompt::new("next"), None).await.unwrap();
    hub.session_unqueue(id.clone(), "review".into()).await.unwrap();
    hub.session_send_queued(id.clone(), "next".into()).await.unwrap();
    hub.live_session(id).await.unwrap().delivered().await;
    assert_eq!(asked.launches(id)[0].agent, chat.agent);
    assert_eq!(asked.prompts_given(id).len(), 1);
}

#[tokio::test]
async fn an_unavailable_queued_model_holds_the_whole_queue_without_a_handoff() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    let missing =
        ModelSelection { agent: AgentKind::Codex, model: ModelName::named("gone"), ..ModelSelection::execution(&chat) };
    let prompt = Prompt::new("review").with_selection(missing.clone());
    hub.session_queue(id.clone(), "review".into(), prompt, None).await.unwrap();
    hub.session_queue(id.clone(), "next".into(), Prompt::new("second"), None).await.unwrap();

    let held = hub.session_send_queued(id.clone(), "not queued".into()).await.unwrap();

    assert!(held.queue_held);
    assert_eq!(held.agent, chat.agent);
    assert_eq!(held.queued.len(), 2);
    assert_eq!(held.queued[0].prompt.selection.as_deref(), Some(&missing));
    assert!(asked.launches(id).is_empty());
}

#[tokio::test]
async fn a_direct_change_cannot_redirect_a_prompt_still_on_its_way_to_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = agents(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = &chat.id;
    hub.session_prompt(id.clone(), None, Prompt::new("plan"), None).await.unwrap();
    hub.live_session(id).await.unwrap().delivered().await;
    let change = protocol::capability::settings::Settings {
        effort: Some(Effort::Low),
        ..protocol::capability::settings::Settings::default()
    };
    let refused = hub.session_configure(id.clone(), change).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(asked.launches(id)[0].settings.effort, Some(chat.effort.clone()));
    assert_eq!(hub.session_get(id.clone()).await.unwrap().effort, chat.effort);
}

#[tokio::test]
async fn a_level_edit_and_an_unranked_model_only_change_the_composer() {
    use protocol::capability::settings::{ModelCatalog, ServiceTier, Settings};
    use protocol::client::sessions::SessionSelect;
    use protocol::model_scale::ModelSpeed;
    use protocol::prompt::SelectionOrigin;

    use crate::hub::AgentOffer;
    use crate::hub::tests::{described, hub_offering};

    let dir = tempfile::tempdir().unwrap();
    let mut codex = described();
    codex.kind = AgentKind::Codex;
    codex.capabilities.settings.speed = Some(protocol::capability::Claimed {});
    let fast = Speed::from("priority".to_owned());
    let tier = ServiceTier { id: fast.clone(), name: "Fast".to_owned() };
    let model = protocol::fixtures::offer("gpt-6.3-astra", "Astra", &Effort::ALL, Effort::Medium);
    let pref = ModelSpeed { agent: codex.kind, model: model.model.clone(), speed: Speed::from("ultrafast".to_owned()) };
    let other = protocol::fixtures::offer("orchard", "Orchard", &[], Effort::Unset);
    let models = ModelCatalog { offered: vec![other.clone(), model.with_codex_tiers(vec![tier])], default_model: None };
    let hub = hub_offering(dir.path(), vec![AgentOffer::static_models(codex, models.clone())]);
    hub.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    let chat = hub.session_create("w".into(), AgentKind::Codex, Settings::default(), None).await.unwrap();
    let mut prefs = hub.store.model_preferences().unwrap();
    prefs.speeds.push(pref);
    let prefs = hub.store.save_model_preferences(prefs, None, || Ok(())).unwrap().unwrap();
    let choice = prefs.resolve(prefs.start_level_id, |_| Some(&models)).unwrap();
    let mut picked = hub
        .session_select(SessionSelect::at_level(chat.id.clone(), prefs.start_level_id, choice.clone()))
        .await
        .unwrap();
    assert_eq!(picked.composer_selection(), choice);
    assert_eq!(picked.composer_selection().speed, fast);
    assert_eq!(picked.composer.as_ref().unwrap().origin, SelectionOrigin::Level(prefs.start_level_id));
    // The picker still shows Ultrafast from before the account lost that tier.
    picked.composer.as_mut().unwrap().selection.speed = Speed::from("ultrafast".to_owned());
    let effort = Settings { effort: Some(Effort::Xhigh), ..Settings::default() };
    let next = hub.session_select(SessionSelect::picking(&picked, effort)).await.unwrap();
    assert_eq!(next.composer_selection().speed, fast);
    let manual = Settings { model: Some(other.model), effort: Some(Effort::Unset), ..Settings::default() };
    let manual = hub.session_select(SessionSelect::picking(&next, manual)).await.unwrap();
    assert_eq!(manual.composer_selection().speed, Speed::Standard);
    assert_eq!(prefs.matching(&manual.composer_selection()), None);
    assert_eq!(ModelSelection::execution(&manual), ModelSelection::execution(&chat));
}
