use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::model::{AgentDescription, AgentKind, LoginDescription, ModelName};

/// Aliases, so these stay the newest of each without a release here. There's no `default`, since a chat always says
/// which model it runs.
pub(super) const MODELS: [(ModelName, &str); 4] = [
    (ModelName::named("fable"), "Fable"),
    (ModelName::named("opus"), "Opus"),
    (ModelName::named("sonnet"), "Sonnet"),
    (ModelName::named("haiku"), "Haiku"),
];

pub(super) const EFFORTS: [Effort; 5] = [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max];

/// `docs/spec/chats.md` has why it's Opus at Extra high.
pub(super) const STARTS_ON: (ModelName, Effort) = (ModelName::named("opus"), Effort::Xhigh);

/// An interactive terminal app, as `docs/reference/claude-cli.md` says, so the person runs it themselves.
const MAKES_A_TOKEN: &str = "claude setup-token";

/// As the CLI says where it shows the token: "valid for 1 year".
const A_TOKEN_LASTS_MS: i64 = 365 * 24 * 60 * 60 * 1000;

pub fn static_models() -> ModelCatalog {
    crate::model_offers::models(&MODELS, &EFFORTS, &STARTS_ON)
}

pub fn description() -> AgentDescription {
    AgentDescription {
        sign_in: None,
        kind: AgentKind::Claude,
        capabilities: super::claims::claims(),
        name: "Claude Code".to_string(),
        managed_version: None,
        usage_heading: "Claude usage".to_string(),
        login: Some(LoginDescription { made_with: MAKES_A_TOKEN.to_string(), lasts_ms: Some(A_TOKEN_LASTS_MS) }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hub_can_hold_a_token_that_setup_token_makes_which_lasts_a_year() {
        let login = description().login.unwrap();

        assert_eq!(login.made_with, "claude setup-token");
        assert_eq!(login.lasts_ms, Some(31_536_000_000));
    }

    #[test]
    fn a_chat_starts_on_opus_at_extra_high_in_full_access() {
        let defaults = description().defaults(Some(&static_models()));

        assert_eq!((defaults.model, defaults.effort), (Some(ModelName::named("opus")), Some(Effort::Xhigh)));
        assert_eq!(defaults.mode, Some(crate::claude::claims::full_access()));
    }

    #[test]
    fn every_level_offered_has_a_name_the_cli_takes_and_max_is_the_most() {
        let efforts = static_models().efforts_for(&STARTS_ON.0);
        for effort in &efforts {
            assert!(crate::claude::effort::level(effort).is_some(), "{effort:?}");
        }
        assert_eq!(efforts.last(), Some(&Effort::Max), "{efforts:?}");
    }
}
