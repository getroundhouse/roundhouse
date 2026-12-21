use protocol::capability::calls::call::StartSubagent;
use protocol::capability::settings::PersonaName;

pub const UNTITLED: &str = "Agent";

pub fn description(start: &StartSubagent) -> Option<&str> {
    start.description.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

pub fn title(start: &StartSubagent) -> &str {
    description(start).unwrap_or(UNTITLED)
}

pub fn prompt(start: &StartSubagent) -> Option<&str> {
    Some(start.prompt.as_str()).filter(|s| !s.trim().is_empty())
}

pub fn kind(start: &StartSubagent) -> Option<&str> {
    start.persona.as_ref().map(PersonaName::as_str)
}

const DEFAULT_KIND: &str = "general-purpose";

/// Any kind but the default, since only a kind chosen for the work, such as `Explore`, says what the subagent can do.
pub fn shown_kind(kind: Option<&str>) -> Option<&str> {
    kind.filter(|kind| *kind != DEFAULT_KIND)
}

/// Until the subagent reports, a foreground call can already have returned its report.
pub fn report<'a, I>(
    invocation: Option<&'a protocol::client::reader::Invocation>,
    answer: Option<&'a super::Answer<'_, I>>,
) -> Option<&'a str> {
    invocation.and_then(|link| link.report.as_deref()).or_else(|| answer.and_then(super::Answer::prose))
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::Call;
    use protocol::capability::calls::call::{Runs, StartSubagent};

    use super::shown_kind;
    use crate::calls::typed;

    #[test]
    fn only_a_kind_other_than_the_default_is_shown() {
        assert_eq!(shown_kind(Some("Explore")), Some("Explore"));
        assert_eq!(shown_kind(Some("code-reviewer")), Some("code-reviewer"), "a project's agent");
        assert_eq!(shown_kind(Some("general-purpose")), None);
        assert_eq!(shown_kind(None), None);
    }

    /// Codex leaves what a subagent was asked empty.
    #[test]
    fn a_typed_hand_off_is_drawn_as_a_subagent_s_call() {
        fn read(call: &Call) -> (&str, Option<&str>, Option<&str>) {
            let Call::Subagent(agent) = call else { panic!("drawn as another kind") };
            (super::title(agent), super::kind(agent), super::prompt(agent))
        }

        let start = |description: Option<&str>, prompt: &str| {
            Call::Subagent(StartSubagent {
                persona: Some("explorer".into()),
                description: description.map(Into::into),
                prompt: prompt.into(),
                model: None,
                effort: None,
                runs: Runs::Background,
                resumes: None,
            })
        };
        let (asked, silent) = (start(Some("/root/reviewer"), "Look"), start(Some(" "), " "));
        assert_eq!(read(&asked), ("/root/reviewer", Some("explorer"), Some("Look")));
        assert_eq!(read(&silent), ("Agent", Some("explorer"), None), "saying nothing");
        let started = start(Some("/root/reviewer"), "");
        assert_eq!(typed::summary(&started).as_deref(), Some("/root/reviewer"));
    }
}
