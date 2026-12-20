use protocol::capability::settings::Effort;
#[cfg(test)]
use protocol::capability::settings::Settings;
use protocol::model::{AgentDescription, AgentKind, ModelName};

// `agy`'s catalog, as `docs/reference/antigravity-cli.md` records it: the Gemini models in its order, then the Claude
// models it offers only under Google OAuth.
const MODELS: [(&str, &str, &[Effort], Effort); 7] = [
    // `agy models` lists Neon's High level first.
    ("gemini-4-neon", "Gemini 4 Neon", &[Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh], Effort::High),
    ("gemini-4-carbon", "Gemini 4 Carbon", &[Effort::Low, Effort::Medium, Effort::High], Effort::Medium),
    (
        "gemini-4-hydrogen",
        "Gemini 4 Hydrogen",
        &[Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh],
        Effort::High,
    ),
    ("gemini-4-argon", "Gemini 4 Argon", &[Effort::Low, Effort::Medium, Effort::High], Effort::Medium),
    ("gemini-3.8-flash", "Gemini 3.8 Flash", &[Effort::Low, Effort::Medium, Effort::High], Effort::Low),
    // `agy` doesn't say a Claude model's default thinking level, so each takes the middle one.
    ("claude-opus-5-5", "Claude Opus 5.5", &[Effort::Low, Effort::Medium, Effort::High], Effort::Medium),
    ("claude-sonnet-5-5", "Claude Sonnet 5.5", &[Effort::Low, Effort::Medium, Effort::High], Effort::Medium),
];

/// One a Google account and an API key are both offered.
pub(super) const TITLE_MODEL: &str = "gemini-4-hydrogen";
#[cfg(any(test, feature = "testing"))]
pub(super) const TRIAL_MODEL: &str = "gemini-4-hydrogen";

pub fn static_models() -> protocol::capability::settings::ModelCatalog {
    use protocol::capability::settings::{Input, ModelCatalog, ModelOffer, Stage};
    ModelCatalog {
        // Its own default, the first it lists.
        default_model: Some(ModelName::named(MODELS[0].0)),
        offered: MODELS
            .into_iter()
            .map(|(model, label, efforts, default)| ModelOffer {
                model: ModelName::named(model),
                label: label.into(),
                description: None,
                model_provider: Some("Google".into()),
                efforts: efforts.iter().cloned().map(protocol::capability::settings::EffortOffer::Id).collect(),
                default_effort: Some(default.clone()),
                speeds: Vec::new(),
                inputs: vec![Input::Images],
                context_tokens: None,
                price: None,
                stage: Stage::Current,
            })
            .collect(),
    }
}

pub fn description() -> AgentDescription {
    AgentDescription {
        sign_in: None,
        kind: AgentKind::Antigravity,
        capabilities: super::claims::claims(),
        name: "Antigravity".into(),
        managed_version: None,
        usage_heading: "Antigravity usage".into(),
        // `agy` keeps this machine's login, which Roundhouse never reads.
        login: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_keeps_each_models_efforts_and_defaults() {
        let agent = description();
        let models = static_models();
        assert_eq!(agent.defaults(Some(&models)).model, Some(ModelName::named("gemini-4-neon")));
        assert_eq!(agent.defaults(Some(&models)).effort, Some(Effort::High));
        let neon = ModelName::named("gemini-4-neon");
        let hydrogen = ModelName::named("gemini-4-hydrogen");
        let carbon = ModelName::named("gemini-4-carbon");
        let opus = ModelName::named("claude-opus-5-5");
        let sonnet = ModelName::named("claude-sonnet-5-5");
        assert_eq!(models.efforts_for(&neon), [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh]);
        assert!(models.efforts_for(&hydrogen).contains(&Effort::Xhigh));
        assert!(!models.efforts_for(&carbon).contains(&Effort::Xhigh));
        assert_eq!(models.efforts_for(&opus), [Effort::Low, Effort::Medium, Effort::High]);
        assert_eq!(models.efforts_for(&sonnet), [Effort::Low, Effort::Medium, Effort::High]);
        assert_eq!(models.effort_for_choice(&carbon, Some(&Effort::Xhigh)), Effort::Medium);
        assert_eq!(models.effort_for_choice(&neon, Some(&Effort::Xhigh)), Effort::Xhigh);
        assert_eq!(models.effort_for_choice(&opus, Some(&Effort::Xhigh)), Effort::Medium);
        assert_eq!(models.effort_for_choice(&sonnet, Some(&Effort::High)), Effort::High);
        assert_eq!(models.effort_for_choice(&hydrogen, Some(&Effort::Low)), Effort::Low);
        let disallowed = Settings { model: Some(carbon), effort: Some(Effort::Xhigh), ..Settings::default() };
        assert!(agent.takes(Some(&models), &disallowed).is_err());
    }
}
