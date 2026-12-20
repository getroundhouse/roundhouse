use protocol::model::{AgentDescription, AgentKind, LoginDescription};

/// An interactive terminal app, as `docs/reference/claude-cli.md` says, so the person runs it themselves.
const MAKES_A_TOKEN: &str = "claude setup-token";

/// As the CLI says where it shows the token: "valid for 1 year".
const A_TOKEN_LASTS_MS: i64 = 365 * 24 * 60 * 60 * 1000;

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
    fn a_chat_starts_in_full_access_without_static_models() {
        let defaults = description().defaults(None);

        assert_eq!((defaults.model, defaults.effort), (None, None));
        assert_eq!(defaults.mode, Some(crate::claude::claims::full_access()));
    }
}
