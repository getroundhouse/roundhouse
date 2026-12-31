use std::sync::Arc;

use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::{Effort, Settings, Speed};
use protocol::client::chat_controls::{ChatControlsClient, ModelPick};
use protocol::client::chats::{ChatCreate, ChatRefusal, ChatsClient, InitialSettings};
use protocol::client::{ApiError, ErrorCode};
use protocol::fixtures::{full_access, plan_mode};
use protocol::model::{AgentDescription, AgentKind, ChatId, DraftToKeep, ModelName};
use tokio::runtime::Handle;

use super::super::discovery::PreflightAnswer;
use super::pinning::hub_with_providers;
use crate::chat::ChatSettings;
use crate::hub::tests::{claimed, described, described_models, hub_describing, hub_in, hub_offering, until_chat};
use crate::hub::{AgentOffer, Hub, new_id};

const W: &str = "w";

fn ready(hub: &Hub) {
    hub.store.workspace_ready(&W.into(), "/w", &"alder".into(), "main").unwrap();
}

fn code<T>(result: &Result<T, ApiError>) -> Option<ErrorCode> {
    result.as_ref().err().map(|e| e.code)
}

fn settings(hub: &Hub, id: &ChatId) -> ChatSettings {
    let (selection, mode) = hub.store.chat_settings(id).unwrap();
    ChatSettings::from_choice(selection, mode)
}

async fn create(hub: &Arc<Hub>, agent: AgentKind, settings: InitialSettings) -> Result<ChatId, ChatRefusal> {
    let client = ChatsClient::new(hub.seven_for_test("desktop", Handle::current()));
    let id = ChatId::from(new_id());
    let request = ChatCreate { id: id.clone(), request_id: new_id().into(), workspace_id: W.into(), agent, settings };
    client.create(request).await.unwrap()?;
    Ok(id)
}

async fn refuses_creation(hub: &Arc<Hub>, agent: AgentKind, settings: InitialSettings) {
    let before = hub.store.chats(&W.into()).unwrap();

    let result = create(hub, agent, settings).await;

    assert!(matches!(result, Err(ChatRefusal::Invalid(_))), "{result:?}");
    assert_eq!(hub.store.chats(&W.into()).unwrap(), before);
}

#[tokio::test]
async fn a_new_chat_runs_what_its_agents_description_says_unless_it_names_something_else() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    ready(&hub);

    let made = create(&hub, AgentKind::Claude, InitialSettings::default()).await.unwrap();
    let chosen = InitialSettings { effort: Some(Effort::Low), ..InitialSettings::default() };
    let low = create(&hub, AgentKind::Claude, chosen).await.unwrap();

    let defaults = described().defaults(Some(&described_models()));
    let given = ChatSettings {
        speed: Speed::Standard,
        model: defaults.model.unwrap(),
        mode: full_access(),
        effort: defaults.effort.unwrap(),
    };
    assert_eq!(settings(&hub, &made), given);
    assert_eq!(settings(&hub, &low), ChatSettings { effort: Effort::Low, ..given });
}

#[tokio::test]
async fn a_kind_of_agent_the_hub_has_no_description_of_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_describing(dir.path(), Vec::new());
    ready(&hub);
    let other = tempfile::tempdir().unwrap();
    let claudes = hub_in(other.path());
    ready(&claudes);

    refuses_creation(&hub, AgentKind::Claude, InitialSettings::default()).await;
    refuses_creation(&claudes, AgentKind::Unknown, InitialSettings::default()).await;
}

#[tokio::test]
async fn an_effort_or_a_mode_the_agent_isnt_offered_is_refused_for_a_new_chat_and_for_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    ready(&hub);
    let agent = AgentKind::Claude;
    let id = create(&hub, agent, InitialSettings::default()).await.unwrap();
    let before = settings(&hub, &id);

    for (effort, mode) in
        [(Some(Effort::Max), None), (Some(Effort::Unknown), None), (None, Some(ApprovalMode::UNKNOWN))]
    {
        let initial = InitialSettings { effort: effort.clone(), mode, ..InitialSettings::default() };
        refuses_creation(&hub, agent, initial).await;
        let change = Settings { effort, mode, ..Settings::default() };
        let changed = hub.configure_chat(id.clone(), agent, change, None).await;
        assert_eq!(code(&changed), Some(ErrorCode::InvalidRequest), "{changed:?}");
        assert_eq!(settings(&hub, &id), before);
    }

    let low = Settings { effort: Some(Effort::Low), ..Settings::default() };
    hub.configure_chat(id.clone(), agent, low, None).await.unwrap();
    assert_eq!(settings(&hub, &id), ChatSettings { effort: Effort::Low, ..before });
}

#[tokio::test]
async fn mode_follows_the_running_agent_and_leaves_the_composer_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut codex = described();
    codex.kind = AgentKind::Codex;
    let hub = hub_describing(dir.path(), vec![described(), codex]);
    ready(&hub);
    let id = create(&hub, AgentKind::Claude, InitialSettings::default()).await.unwrap();
    let client = ChatControlsClient::new(hub.seven_for_test("phone", Handle::current()));
    let current = hub.store.chat_selection(&id).unwrap();
    let mut pick = ModelPick::new(current.clone(), None);
    pick.agent = AgentKind::Codex;
    client.choose_model(id.clone(), pick).await.unwrap().unwrap();
    let composer = hub.store.composer(&id);

    let stale = client.set_mode(id.clone(), AgentKind::Codex, plan_mode()).await.unwrap();
    assert!(matches!(stale, Err(ChatRefusal::Conflict(_))), "{stale:?}");
    let unknown = client.set_mode(id.clone(), AgentKind::Claude, ApprovalMode::UNKNOWN).await.unwrap();
    assert!(matches!(unknown, Err(ChatRefusal::Invalid(_))), "{unknown:?}");
    assert_eq!(hub.store.chat_settings(&id).unwrap(), (current.clone(), full_access()));
    let mut controls = client.state(id.clone()).watch().await.unwrap();
    for (typed, mode) in [("a", plan_mode()), ("ab", full_access()), ("abc", full_access())] {
        hub.store.set_draft(&id, &DraftToKeep::new(typed), None).unwrap();
        let rev = client.set_mode(id.clone(), AgentKind::Claude, mode).await.unwrap().unwrap();
        assert_eq!(rev, hub.store.chat(&id).unwrap().rev);
        assert_eq!(until_chat(&mut controls, |chat| chat.rev >= rev).await.agent.mode, mode);
        assert_eq!(hub.store.chat_settings(&id).unwrap(), (current.clone(), mode));
        assert_eq!(hub.store.composer(&id), composer);
    }
}

#[tokio::test]
async fn a_change_is_refused_for_the_settings_it_leaves_the_chat_with_as_well_as_for_what_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let mut catalog = described_models();
    catalog.offered.push(protocol::fixtures::offer("haiku", "Haiku", &[Effort::Low], Effort::Low));
    let hub = hub_offering(dir.path(), vec![AgentOffer::static_models(described(), catalog)]);
    ready(&hub);
    let haiku = ModelName::named("haiku");
    let low = InitialSettings { model: Some(haiku.clone()), effort: Some(Effort::Low), ..InitialSettings::default() };
    let agent = AgentKind::Claude;
    let at_low_on_haiku = create(&hub, agent, low).await.unwrap();
    let at_high_on_sonnet = create(&hub, agent, InitialSettings::default()).await.unwrap();

    let high = Settings { effort: Some(Effort::High), ..Settings::default() };
    let to_haiku = Settings { model: Some(haiku), ..Settings::default() };
    for (id, change) in [(at_low_on_haiku, high), (at_high_on_sonnet, to_haiku)] {
        let before = settings(&hub, &id);
        let changed = hub.configure_chat(id.clone(), agent, change, None).await;
        assert_eq!(code(&changed), Some(ErrorCode::InvalidRequest), "{changed:?}");
        assert_eq!(settings(&hub, &id), before);
    }
}

#[tokio::test]
async fn a_discovered_model_without_effort_requires_clearing_the_previous_effort() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_providers(dir.path(), false, Some("0.178.0"), Vec::new());
    hub.set_preflight_stand_in(Some(Arc::new(|_, _, _| {
        let mut catalog = described_models();
        catalog.offered.push(protocol::fixtures::offer("orchard", "Orchard", &[], Effort::Unset));
        Ok(PreflightAnswer::Found { catalog, account: None })
    })));
    hub.publish_providers().await;
    ready(&hub);
    let agent = AgentKind::Codex;
    let id = create(&hub, agent, InitialSettings::default()).await.unwrap();
    let before = settings(&hub, &id);
    let change = async |model, effort| {
        let settings = Settings { model: Some(ModelName::named(model)), effort, ..Settings::default() };
        hub.configure_chat(id.clone(), agent, settings, None).await
    };

    for refused in [change("gone", None).await, change("orchard", Some(Effort::None)).await] {
        assert_eq!(code(&refused), Some(ErrorCode::InvalidRequest), "{refused:?}");
        assert_eq!(settings(&hub, &id), before);
    }
    change("orchard", Some(Effort::Unset)).await.unwrap();
    let cleared = settings(&hub, &id);
    assert_eq!((cleared.model, cleared.effort), (ModelName::named("orchard"), Effort::Unset));
}

#[tokio::test]
async fn only_an_agent_that_compacts_when_asked_is_asked_to() {
    let dir = tempfile::tempdir().unwrap();
    let mut claims = claimed();
    claims.context.compaction = None;
    let doesnt = AgentDescription { capabilities: claims, ..described() };
    let doesnt = hub_describing(dir.path(), vec![doesnt]);
    ready(&doesnt);

    let refused = doesnt.compact_chat("s".into(), "button".into(), None).await;

    assert_eq!(code(&refused), Some(ErrorCode::InvalidRequest), "{refused:?}");
    let other = tempfile::tempdir().unwrap();
    let does = hub_in(other.path());
    ready(&does);
    // Past the description, to the chat's own refusal, since its agent has had no turn.
    let refused = does.compact_chat("s".into(), "button".into(), None).await;
    assert_eq!(code(&refused), Some(ErrorCode::Conflict), "{refused:?}");
}

#[tokio::test]
async fn the_hub_lists_each_kind_it_was_given() {
    let dir = tempfile::tempdir().unwrap();

    let hub = hub_in(dir.path());

    assert_eq!(hub.agent_list(), [described()]);
}
