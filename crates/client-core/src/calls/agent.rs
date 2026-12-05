use protocol::capability::calls::call::StartSubagent;
use protocol::capability::settings::PersonaName;

pub struct Agent<'a> {
    description: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub prompt: Option<&'a str>,
}

pub const UNTITLED: &str = "Agent";

impl<'a> Agent<'a> {
    pub(super) fn typed(start: &'a StartSubagent) -> Self {
        let said = |text: &'a str| Some(text.trim()).filter(|text| !text.is_empty());
        Self {
            description: start.description.as_deref().and_then(said),
            kind: start.persona.as_ref().map(PersonaName::as_str),
            prompt: Some(start.prompt.as_str()).filter(|prompt| !prompt.trim().is_empty()),
        }
    }

    pub fn title(&self) -> &'a str {
        self.description.unwrap_or(UNTITLED)
    }

    pub fn described(&self) -> Option<&'a str> {
        self.description
    }
}

const DEFAULT_KIND: &str = "general-purpose";

/// Any kind but the default, since only a kind chosen for the work, such as `Explore`, says what the subagent can do.
pub fn shown_kind(kind: Option<&str>) -> Option<&str> {
    kind.filter(|kind| *kind != DEFAULT_KIND)
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::Call;
    use protocol::capability::calls::call::{Runs, StartSubagent};

    use super::shown_kind;
    use crate::calls::{Recorded, ToolCall};

    #[spec_link::spec("chats/subagents.md", "when-the-agent-starts-a-subagent-the-chat-shows-one-line-for-it")]
    #[test]
    fn only_a_kind_other_than_the_default_is_shown() {
        assert_eq!(shown_kind(Some("Explore")), Some("Explore"));
        assert_eq!(shown_kind(Some("code-reviewer")), Some("code-reviewer"), "a project's agent");
        assert_eq!(shown_kind(Some("general-purpose")), None);
        assert_eq!(shown_kind(None), None);
    }

    /// Codex leaves what a subagent was asked empty.
    #[spec_link::spec("chats/subagents.md", "subagents-look-the-same-whichever-agent-started-them")]
    #[test]
    fn a_typed_hand_off_is_drawn_as_a_subagent_s_call() {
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
        let read = |call| {
            let ToolCall::Agent(agent) = ToolCall::read(Recorded::Typed(call)) else { panic!("drawn as another kind") };
            (agent.title(), agent.kind, agent.prompt)
        };

        let (asked, silent) = (start(Some("/root/reviewer"), "Look"), start(Some(" "), " "));
        assert_eq!(read(&asked), ("/root/reviewer", Some("explorer"), Some("Look")));
        assert_eq!(read(&silent), ("Agent", Some("explorer"), None), "saying nothing");
        let started = start(Some("/root/reviewer"), "");
        assert_eq!(Recorded::Typed(&started).summary().as_deref(), Some("/root/reviewer"));
    }
}
