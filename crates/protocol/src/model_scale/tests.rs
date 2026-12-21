use super::*;
use crate::capability::settings::{Effort, ModelCatalog, ServiceTier, Speed};
use crate::fixtures::offer;
use crate::model::{AgentKind, ModelName, Rev};
use crate::prompt::{ModelSelection, SelectionOrigin};

fn choice(model: &'static str, effort: Effort) -> ModelChoice {
    ModelChoice { agent: AgentKind::Claude, model: ModelName::named(model), effort }
}

fn scale() -> ModelPreferences {
    ModelPreferences {
        rev: Rev::default(),
        custom: true,
        start_level_id: ScaleLevelId(5),
        speeds: Vec::new(),
        levels: vec![
            ScaleLevel { id: ScaleLevelId(5), choices: vec![choice("opus", Effort::High)] },
            ScaleLevel { id: ScaleLevelId(2), choices: vec![choice("opus", Effort::Xhigh)] },
        ],
    }
}

#[test]
fn validation_preserves_stable_ids_and_rejects_ambiguous_choices() {
    let mut prefs = scale();
    prefs.levels.reverse();
    assert!(prefs.valid());
    assert_eq!(prefs.level(prefs.start_level_id).unwrap().choices[0].effort, Effort::High);
    let mut broken = prefs.clone();
    broken.levels[0].id = prefs.start_level_id;
    assert!(!broken.valid());
    broken = prefs.clone();
    broken.levels[0].choices.clear();
    assert!(!broken.valid());
    broken = prefs.clone();
    broken.levels[0].choices.push(choice("opus", Effort::High));
    assert!(!broken.valid());
    broken = prefs.clone();
    broken.start_level_id = ScaleLevelId(9);
    assert!(!broken.valid());
    broken.levels.clear();
    assert!(!broken.valid());
    for i in 10..=15 {
        prefs.levels.push(ScaleLevel {
            id: ScaleLevelId(i),
            choices: vec![ModelChoice {
                model: ModelName::try_from(format!("model-{i}")).unwrap(),
                ..choice("a", Effort::Unset)
            }],
        });
        assert_eq!(prefs.valid(), i < 15);
    }
}

#[test]
fn aliases_follow_discovery_while_pins_stay_exact() {
    let mut prefs = scale();
    let pin = "claude-opus-5-5";
    prefs.levels[0].choices.push(choice(pin, Effort::High));
    assert!(prefs.valid());
    let mut models = crate::fixtures::claude_models();
    let pos = models.offered.iter().position(|o| o.model.as_str() == "opus").unwrap();
    models.offered[pos].resolved_model = Some(ModelName::named(pin));
    let pinned = &prefs.levels[0].choices[1];
    let exact = prefs.select(pinned, &models).unwrap();
    assert_eq!(exact.model.as_str(), pin);
    assert_eq!(prefs.matching(&exact), Some(prefs.start_level_id));
    models.offered[pos].resolved_model = Some(ModelName::named("claude-opus-5-6"));
    assert!(prefs.select(pinned, &models).is_none());
    assert_eq!(prefs.resolve(prefs.start_level_id, |_| Some(&models)).unwrap().model.as_str(), "opus");
    let manual = ModelSelection { model: ModelName::named("unranked"), ..exact };
    assert_eq!(prefs.matching(&manual), None);
}

#[test]
fn an_unavailable_effort_or_model_never_borrows_another_offers_efforts() {
    let mut prefs = scale();
    let models = ModelCatalog {
        offered: vec![offer("opus", "Opus", &[Effort::Low], Effort::Low), offer("plain", "Plain", &[], Effort::Unset)],
        default_model: None,
    };
    assert!(prefs.resolve(prefs.start_level_id, |_| Some(&models)).is_none());
    assert!(prefs.select(&choice("gone", Effort::Low), &models).is_none());
    prefs.levels[0].choices.push(choice("plain", Effort::Unset));
    assert!(prefs.valid());
    let selected = prefs.resolve(prefs.start_level_id, |_| Some(&models)).unwrap();
    assert_eq!((selected.effort, selected.speed), (Effort::Unset, Speed::Standard));
}

fn tier(id: &str, label: &str) -> ServiceTier {
    ServiceTier { id: Speed::from(id.to_owned()), name: label.to_owned() }
}

#[test]
fn speeds_follow_the_model_across_efforts_and_fall_back_only_in_known_order() {
    let mut prefs = scale();
    for level in &mut prefs.levels {
        level.choices[0].agent = AgentKind::Codex;
    }
    let fast = tier("priority", "Fast");
    let ultra = tier("ultrafast", "Ultrafast");
    let new = tier("future", "Fastest");
    let base = offer("opus", "Example", &[Effort::High, Effort::Xhigh], Effort::High);
    let mut models = ModelCatalog {
        offered: vec![base.clone().with_codex_tiers(vec![new.clone(), fast.clone()])],
        default_model: None,
    };
    prefs.speeds.push(ModelSpeed { agent: AgentKind::Codex, model: base.model.clone(), speed: ultra.id.clone() });
    for level in &prefs.levels {
        let selected = prefs.resolve(level.id, |_| Some(&models)).unwrap();
        assert_eq!(selected.speed, fast.id);
        assert_eq!(prefs.matching(&selected), Some(level.id));
    }
    assert_eq!(prefs.usual_speed(AgentKind::Claude, &base.model), &Speed::Standard);
    assert_eq!(models.offered[0].preferred_speed(&new.id), new.id);
    models.offered[0] = base.clone().with_codex_tiers(vec![ultra.clone()]);
    assert_eq!(models.offered[0].preferred_speed(&new.id), Speed::Standard);
    assert_eq!(models.offered[0].preferred_speed(&fast.id), Speed::Standard);
    assert_eq!(prefs.resolve(prefs.start_level_id, |_| Some(&models)).unwrap().speed, ultra.id);
    models.offered[0] = base;
    assert_eq!(prefs.resolve(prefs.start_level_id, |_| Some(&models)).unwrap().speed, Speed::Standard);
    assert_eq!(prefs.speeds[0].speed, ultra.id);
    prefs.speeds.push(prefs.speeds[0].clone());
    assert!(!prefs.valid());
}

#[test]
fn open_speed_ids_and_existing_values_round_trip() {
    for name in ["standard", "fast", "flex", "priority", "ultrafast", "new-tier"] {
        let speed = Speed::from(name.to_owned());
        assert_eq!(serde_json::to_value(&speed).unwrap(), name);
        let encoded = rrpc::minicbor::to_vec(&speed).unwrap();
        assert_eq!(rrpc::minicbor::decode::<Speed>(&encoded).unwrap(), speed);
    }
    for id in ["", "unknown", "default", "invalid id"] {
        assert_eq!(Speed::from(id.to_owned()).id(), None);
    }
    for origin in [SelectionOrigin::Level(ScaleLevelId(12)), SelectionOrigin::Manual, SelectionOrigin::Unknown] {
        let text = serde_json::to_string(&origin).unwrap();
        assert_eq!(serde_json::from_str::<SelectionOrigin>(&text).unwrap(), origin);
    }
}
