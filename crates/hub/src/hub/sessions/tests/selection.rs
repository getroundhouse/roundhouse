use std::sync::Arc;

use protocol::capability::approvals::Modes;
use protocol::capability::conversation::HistoryFormat;
use protocol::capability::settings::{Effort, Settings, Speed};
use protocol::client::ErrorCode;
use protocol::client::accounts::{AccountConnect, Choice};
use protocol::client::sessions::SessionSelect;
use protocol::fixtures::full_access;
use protocol::model::{AgentKind, LoginToken, ModelName};
use protocol::prompt::ModelSelection;

use crate::hub::Hub;
use crate::hub::tests::{described, hub_describing};

/// Codex can take over from Claude, but not plan.
fn claude_and_codex(dir: &std::path::Path) -> Arc<Hub> {
    let mut claude = described();
    claude.capabilities.conversation.handoff = Some(HistoryFormat::Messages);
    let mut codex = claude.clone();
    codex.kind = AgentKind::Codex;
    codex.name = "Codex".into();
    codex.capabilities.approvals.modes = Some(Modes { default: full_access(), others: Vec::new() });
    hub_describing(dir, vec![claude, codex])
}

#[tokio::test]
async fn a_picker_edit_changes_the_composer_and_leaves_the_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let hub = claude_and_codex(dir.path());
    let before = hub.session_get("s".into()).await.unwrap();
    let picking = SessionSelect {
        level_id: None,
        speed: None,
        id: before.id.clone(),
        agent: AgentKind::Codex,
        model: Some(ModelName::named("sonnet")),
        effort: Some(Effort::Low),
    };
    let picked = hub.session_select(picking).await.unwrap();
    assert_eq!(picked.composer_selection().agent, AgentKind::Codex);
    assert_eq!(ModelSelection::execution(&picked), ModelSelection::execution(&before));
    assert_eq!((picked.last_seq, &picked.account), (before.last_seq, &before.account));
}

#[tokio::test]
async fn a_choice_the_chat_couldnt_go_on_with_is_refused_before_its_saved() {
    let dir = tempfile::tempdir().unwrap();
    let hub = claude_and_codex(dir.path());
    let chat = hub.session_get("s".into()).await.unwrap();
    let choice = |agent| ModelSelection {
        agent,
        model: ModelName::named("sonnet"),
        effort: Effort::Low,
        ..ModelSelection::execution(&chat)
    };
    let refused = async |chat, choice| hub.check_selection(chat, &choice).await.map_err(|e| e.code).err();

    assert_eq!(refused(&chat, choice(AgentKind::Codex)).await, None);
    for wrong in [
        ModelSelection { model: ModelName::named("gone"), ..choice(AgentKind::Codex) },
        ModelSelection { effort: Effort::Max, ..choice(AgentKind::Claude) },
        ModelSelection { speed: Speed::Fast, ..choice(AgentKind::Claude) },
    ] {
        assert_eq!(refused(&chat, wrong).await, Some(ErrorCode::InvalidRequest));
    }
    let planning = protocol::model::Session { mode: protocol::fixtures::plan_mode(), ..chat.clone() };
    assert_eq!(refused(&planning, choice(AgentKind::Codex)).await, Some(ErrorCode::Unsupported));

    let token = LoginToken::new("synthetic-token".to_owned());
    let connect = AccountConnect { agent: AgentKind::Codex, name: "Work".into(), token, account: None };
    let account = hub.account_connect(connect).await.unwrap().id;
    hub.reserve_all_for_test(account).await;
    hub.select_for_test(AgentKind::Codex, Choice::Automatic).await;
    let spent = hub.check_selection(&chat, &choice(AgentKind::Codex)).await.unwrap_err();
    assert_eq!(spent.message, crate::logins::NO_ACCOUNT_TO_SPARE);
}

#[tokio::test]
async fn a_level_edit_and_an_unranked_model_only_change_the_composer() {
    use protocol::capability::settings::{ModelCatalog, ServiceTier};
    use protocol::model_scale::ModelSpeed;
    use protocol::prompt::SelectionOrigin;

    use crate::hub::AgentOffer;
    use crate::hub::tests::hub_offering;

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
