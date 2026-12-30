use std::sync::Arc;

use protocol::capability::approvals::Modes;
use protocol::capability::conversation::HistoryFormat;
use protocol::capability::settings::{Effort, ModelCatalog, ServiceTier, Speed};
use protocol::client::ErrorCode;
use protocol::client::accounts::{AccountConnect, Choice};
use protocol::client::chat_controls::{ChatControlsClient, ModelPick};
use protocol::client::chats::ChatRefusal;
use protocol::fixtures::full_access;
use protocol::model::{AgentKind, ChatId, LoginToken, ModelName};
use protocol::model_scale::{ModelSpeed, ScaleLevelId};
use protocol::prompt::{ComposerSelection, ModelSelection, SelectionOrigin};
use tokio::runtime::Handle;

use crate::hub::tests::{described, hub_describing, hub_offering};
use crate::hub::{AgentOffer, Hub};

/// Codex can take over from Claude only outside plan mode.
fn claude_and_codex(dir: &std::path::Path) -> Arc<Hub> {
    let mut claude = described();
    claude.capabilities.conversation.handoff = Some(HistoryFormat::Messages);
    let mut codex = claude.clone();
    codex.kind = AgentKind::Codex;
    codex.name = "Codex".into();
    codex.capabilities.approvals.modes = Some(Modes { default: full_access(), others: Vec::new() });
    hub_describing(dir, vec![claude, codex])
}

fn choice(agent: AgentKind) -> ModelSelection {
    ModelSelection { agent, model: ModelName::named("sonnet"), effort: Effort::Low, speed: Speed::Standard }
}

#[tokio::test]
async fn picking_and_resetting_change_only_the_composer_even_when_the_running_model_is_missing_from_the_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let hub = claude_and_codex(dir.path());
    let id = ChatId::from("s");
    let client = ChatControlsClient::new(hub.seven_for_test("desktop", Handle::current()));
    let phone = ChatControlsClient::new(hub.seven_for_test("phone", Handle::current()));
    let mut watch = phone.state(id.clone()).watch().await.unwrap();
    let mut expected = watch.initial.clone();

    for selection in [choice(AgentKind::Codex), expected.agent.selection.clone()] {
        let pick = ModelPick::new(selection.clone(), None);
        let rev = client.choose_model(id.clone(), pick).await.unwrap().unwrap();
        assert!(rev > expected.rev);
        expected.rev = rev;

        expected.composer = ComposerSelection { selection, origin: SelectionOrigin::Manual };
        let update = waiting::task::for_signal("the other device to see the choice", watch.next()).await.unwrap();
        let rrpc::Update::Value(controls) = update else { panic!("expected a composer edit") };
        assert_eq!(controls, expected);
        assert!(!hub.has_scheduler(&id));
    }

    let pick = || ModelPick::new(expected.composer_selection(), None);
    assert_eq!(client.choose_model(id.clone(), pick()).await.unwrap(), Ok(expected.rev));
    let draft = protocol::model::DraftToKeep::new("unsent");
    let (kept, _) = hub.store.set_draft(&id, &draft, None).unwrap();
    assert!(kept.rev > expected.rev);
    assert_eq!(client.choose_model(id.clone(), pick()).await.unwrap(), Ok(kept.rev));
    expected.rev = kept.rev;
    let update = waiting::task::for_signal("the repeated pick to catch controls up", watch.next()).await.unwrap();
    let rrpc::Update::Value(controls) = update else { panic!("expected the draft's revision") };
    assert_eq!(controls, expected);
}

#[tokio::test]
async fn an_unavailable_model_effort_speed_or_level_leaves_the_composer_alone() {
    let dir = tempfile::tempdir().unwrap();
    let hub = claude_and_codex(dir.path());
    let id = ChatId::from("s");
    let client = ChatControlsClient::new(hub.seven_for_test("phone", Handle::current()));
    let before = hub.store.composer(&id);

    for wrong in [
        choice(AgentKind::Unknown),
        ModelSelection { model: ModelName::named("gone"), ..choice(AgentKind::Codex) },
        ModelSelection { effort: Effort::Max, ..choice(AgentKind::Claude) },
        ModelSelection { speed: Speed::Fast, ..choice(AgentKind::Claude) },
    ] {
        let result = client.choose_model(id.clone(), ModelPick::new(wrong, None)).await.unwrap();
        assert!(matches!(result, Err(ChatRefusal::Invalid(_))), "{result:?}");
        assert_eq!(hub.store.composer(&id), before);
    }
    let outdated = ModelPick::new(choice(AgentKind::Claude), Some(ScaleLevelId(99)));
    let result = client.choose_model(id.clone(), outdated).await.unwrap();
    assert!(matches!(result, Err(ChatRefusal::Conflict(_))), "{result:?}");
    assert_eq!(hub.store.composer(&id), before);
}

#[tokio::test]
async fn prompt_submission_checks_the_offer_handoff_mode_and_available_login() {
    let dir = tempfile::tempdir().unwrap();
    let hub = claude_and_codex(dir.path());
    let id = ChatId::from("s");
    let target = hub.store.prompt_target(&id).unwrap();
    let check = async |mode, choice| {
        hub.check_selection(&id, &target.workspace, &target.current, mode, &choice).await.map_err(|e| e.code)
    };

    assert_eq!(check(target.mode, choice(AgentKind::Codex)).await, Ok(()));
    for wrong in [
        ModelSelection { model: ModelName::named("gone"), ..choice(AgentKind::Codex) },
        ModelSelection { effort: Effort::Max, ..choice(AgentKind::Claude) },
        ModelSelection { speed: Speed::Fast, ..choice(AgentKind::Claude) },
    ] {
        assert_eq!(check(target.mode, wrong).await, Err(ErrorCode::InvalidRequest));
    }
    assert_eq!(check(protocol::fixtures::plan_mode(), choice(AgentKind::Codex)).await, Err(ErrorCode::Unsupported));

    let token = LoginToken::new("synthetic-token".to_owned());
    let connect = AccountConnect { agent: AgentKind::Codex, name: "Work".into(), token, account: None };
    let account = hub.account_connect(connect).await.unwrap().id;
    hub.reserve_all_for_test(account).await;
    hub.select_for_test(AgentKind::Codex, Choice::Automatic).await;
    assert_eq!(check(target.mode, choice(AgentKind::Codex)).await, Err(ErrorCode::Conflict));
}

#[tokio::test]
async fn a_level_keeps_its_preview_and_a_manual_pick_uses_the_available_speed() {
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
    let id = ChatId::from("s");
    let before = hub.store.chat_selection(&id).unwrap();
    let client = ChatControlsClient::new(hub.seven_for_test("desktop", Handle::current()));
    let mut prefs = hub.store.model_preferences().unwrap();
    prefs.speeds.push(pref);
    let prefs = hub.store.save_model_preferences(prefs, None, || Ok(())).unwrap().unwrap();
    let level = prefs.start_level_id;
    let selection = prefs.resolve(level, |_| Some(&models)).unwrap();

    let choose = async |pick| client.choose_model(id.clone(), pick).await.unwrap().unwrap();
    choose(ModelPick::new(selection.clone(), Some(level))).await;
    let picked = hub.store.composer(&id);
    assert_eq!(picked.selection, selection);
    assert_eq!(picked.selection.speed, fast);
    assert_eq!(picked.origin, SelectionOrigin::Level(level));

    let mut effort = ModelPick::new(selection, None);
    effort.speed = None;
    effort.effort = Effort::Xhigh;
    choose(effort).await;
    assert_eq!(hub.store.composer(&id).selection.speed, fast);

    let manual =
        ModelPick { agent: AgentKind::Codex, model: other.model, effort: Effort::Unset, speed: None, level_id: None };
    choose(manual).await;
    let saved = hub.store.composer(&id);
    assert_eq!(saved.selection.speed, Speed::Standard);
    assert_eq!(saved.origin, SelectionOrigin::Manual);
    assert_eq!(prefs.matching(&saved.selection), None);
    assert_eq!(hub.store.chat_selection(&id).unwrap(), before);
}
