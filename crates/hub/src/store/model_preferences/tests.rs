use protocol::capability::settings::{Effort, ModelCatalog, Settings, Speed};
use protocol::client::ErrorCode;
use protocol::model::{AgentKind, ModelName};
use protocol::model_scale::{ModelPreferences, ModelSpeed, ScaleLevelId};
use protocol::prompt::ModelSelection;

use crate::store::Store;
use crate::store::tests::{open_in, store_with_session};

#[test]
fn default_scale_agrees_with_the_review_tool_including_priority() {
    let dir = tempfile::tempdir().unwrap();
    let prefs = open_in(dir.path()).model_preferences().unwrap();
    assert!(prefs.valid());
    assert!(!prefs.custom);
    let reviewed: serde_json::Value =
        serde_json::from_str(include_str!("../../../../../tools/model-scale/proposal.json")).unwrap();
    assert_eq!(reviewed["start"], prefs.start_level_id.0);
    let levels = reviewed["levels"].as_array().unwrap();
    assert_eq!(levels.len(), prefs.levels.len());
    for (shown, level) in levels.iter().zip(prefs.levels) {
        let choices = shown["choices"].as_array().unwrap();
        assert_eq!(choices.len(), level.choices.len());
        for (row, choice) in choices.iter().zip(level.choices) {
            let (agent, model) = match (choice.agent, choice.model.as_str()) {
                (AgentKind::Codex, "gpt-6.2-sol") => ("Codex", "GPT-6.2 Sol"),
                (AgentKind::Codex, "gpt-6.3-astra") => ("Codex", "GPT-6.3 Astra"),
                (AgentKind::Claude, "sonnet") => ("Claude Code", "Claude Sonnet 5.5"),
                (AgentKind::Claude, "opus") => ("Claude Code", "Claude Opus 5.5"),
                (AgentKind::Claude, "fable") => ("Claude Code", "Claude Fable 5.2"),
                (AgentKind::Antigravity, "gemini-helium") => ("Antigravity", "Gemini Helium"),
                (AgentKind::Antigravity, "gemini-4-neon") => ("Antigravity", "Gemini 4 Neon"),
                _ => panic!("unreviewed choice {choice:?}"),
            };
            assert_eq!(row["agent"], agent);
            assert_eq!(row["model"], model);
            assert_eq!(row["effort"], choice.effort.label().unwrap());
        }
    }
}

fn offering(names: &[&'static str]) -> ModelCatalog {
    let offered = names.iter().map(|name| protocol::fixtures::offer(name, name, &Effort::ALL, Effort::High)).collect();
    ModelCatalog { offered, default_model: None }
}

#[test]
fn the_default_resolves_in_priority_order_for_every_agent_subset() {
    let dir = tempfile::tempdir().unwrap();
    let prefs = open_in(dir.path()).model_preferences().unwrap();
    let codex = offering(&["gpt-6.2-sol", "gpt-6.3-astra"]);
    let claude = protocol::fixtures::claude_models();
    let google = offering(&["gemini-helium", "gemini-4-neon"]);
    for mask in 0..8 {
        let available = |agent| match agent {
            AgentKind::Codex => (mask & 1 != 0).then_some(&codex),
            AgentKind::Claude => (mask & 2 != 0).then_some(&claude),
            AgentKind::Antigravity => (mask & 4 != 0).then_some(&google),
            AgentKind::Unknown => None,
        };
        for level in &prefs.levels {
            let selected = prefs.resolve(level.id, available);
            let expected = level.choices.iter().find(|c| available(c.agent).is_some());
            assert_eq!(selected.is_some(), expected.is_some());
            if let Some(selected) = selected {
                assert!(expected.unwrap().matches(&selected));
            }
        }
        let picked = prefs.resolve(prefs.start_level_id, available);
        let expected = match mask {
            1 | 3 | 5 | 7 => Some(("gpt-6.3-astra", Effort::High)),
            2 | 6 => Some(("fable", Effort::Medium)),
            4 => Some(("gemini-4-neon", Effort::High)),
            _ => None,
        };
        assert_eq!(picked.as_ref().map(|p| (p.model.as_str(), p.effort.clone())), expected);
    }
    let only_opus = offering(&["opus"]);
    let last = prefs.resolve(prefs.start_level_id, |a| (a == AgentKind::Claude).then_some(&only_opus)).unwrap();
    assert_eq!((last.model.as_str(), last.effort), ("opus", Effort::Xhigh));
}

#[test]
fn custom_choices_survive_reopening_and_reset_preserves_independent_settings() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = "s".into();
    let chat = store.get_session(&id).unwrap().session;
    let initial = store.model_preferences().unwrap();
    let mut custom = initial.clone();
    custom.custom = true;
    custom.levels.reverse();
    custom.levels[0].choices.reverse();
    custom.start_level_id = ScaleLevelId(3);
    custom.speeds.push(ModelSpeed {
        agent: AgentKind::Codex,
        model: ModelName::named("gpt-6.2-sol"),
        speed: Speed::from("ultrafast".to_owned()),
    });
    let save = |prefs| store.save_model_preferences(prefs, None, || Ok(())).map(Option::unwrap);
    let saved = save(custom).unwrap();
    assert!(saved.rev > initial.rev);
    assert_eq!(save(saved.clone()).unwrap(), saved);
    assert_eq!(save(initial.clone()).unwrap_err().code, ErrorCode::Conflict);
    let bad = ModelPreferences { levels: Vec::new(), ..saved.clone() };
    assert_eq!(save(bad).unwrap_err().code, ErrorCode::InvalidRequest);
    assert_eq!(chat, store.get_session(&id).unwrap().session);
    drop(store);
    let reopened = Store::open(&dir.path().join("hub.db"), &dir.path().join("backups")).unwrap();
    assert_eq!(reopened.model_preferences().unwrap(), saved);
    let reset = ModelPreferences { custom: false, ..saved.clone() };
    let next = reopened.save_model_preferences(reset, None, || Ok(())).unwrap().unwrap();
    assert!(!next.custom);
    assert_eq!(next.levels, initial.levels);
    assert_eq!((next.start_level_id, next.speeds), (saved.start_level_id, saved.speeds));
}

#[test]
fn a_speed_change_alone_is_durable_and_can_be_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = "s".into();
    let initial = store.get_session(&id).unwrap().session;
    let speed = Speed::from("priority".to_owned());
    let set = Settings { speed: Some(speed.clone()), ..Settings::default() };
    store.set_session_settings(&id, &set, None).unwrap();
    drop(store);
    let reopened = Store::open(&dir.path().join("hub.db"), &dir.path().join("backups")).unwrap();
    let chat = reopened.get_session(&id).unwrap().session;
    assert!(chat.rev > initial.rev);
    assert_eq!(ModelSelection::execution(&chat).speed, speed);
    assert_eq!(chat.composer_selection().speed, speed);
    let clear = Settings { speed: Some(Speed::Standard), ..Settings::default() };
    reopened.set_session_settings(&id, &clear, None).unwrap();
    assert_eq!(reopened.get_session(&id).unwrap().session.speed, Speed::Standard);
}
