//! `docs/reference/claude-cli.md` has how the CLI's levels of effort behave.

use protocol::capability::settings::Effort;
use serde_json::Value;

use crate::AgentError;

/// `Ok(None)` when the model exposes no effort control (`Effort::Unset`), `Ok(Some(name))` for any level the CLI can
/// name, or `Err(AgentError::UnknownEffort)` for efforts this build cannot pass to Claude.
pub(super) fn level(effort: &Effort) -> Result<Option<&str>, AgentError> {
    crate::registry::effort_name(effort)
}

/// The effort the CLI applied, not the settings' own `effortLevel`. A level the CLI doesn't know takes `effortLevel`
/// back to the user's level, while the level in use stays as it was.
pub fn applied_effort(settings: &Value) -> Option<&str> {
    settings.pointer("/applied/effort").and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_level_has_the_name_the_cli_gives_it() {
        let names: Vec<_> = Effort::ALL.iter().map(|e| level(e).ok().flatten()).collect();

        assert_eq!(names, [Some("low"), Some("medium"), Some("high"), Some("xhigh"), Some("max"), Some("ultra")]);
        assert_eq!(level(&Effort::Unset).unwrap(), None);
        assert_eq!(level(&Effort::from("turbo".to_string())).unwrap(), Some("turbo"));
        assert!(matches!(level(&Effort::Persistent), Err(AgentError::UnknownEffort)));
        assert!(matches!(level(&Effort::Unknown), Err(AgentError::UnknownEffort)));
    }
}
