//! `docs/reference/claude-cli.md` has how the CLI's levels of effort behave.

use protocol::capability::settings::Effort;
use serde_json::Value;

/// `None` for a level Claude does not offer.
pub(super) fn level(effort: &Effort) -> Option<&'static str> {
    match effort {
        Effort::Low => Some("low"),
        Effort::Medium => Some("medium"),
        Effort::High => Some("high"),
        Effort::Xhigh => Some("xhigh"),
        Effort::Max => Some("max"),
        Effort::Unset
        | Effort::None
        | Effort::Minimal
        | Effort::Persistent
        | Effort::Named(_)
        | Effort::Ultra
        | Effort::Unknown => None,
    }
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
        let names: Vec<_> = Effort::ALL.iter().map(level).collect();

        assert_eq!(names, [Some("low"), Some("medium"), Some("high"), Some("xhigh"), Some("max"), None]);
        assert_eq!(level(&Effort::Unknown), None);
    }
}
