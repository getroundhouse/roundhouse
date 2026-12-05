use super::first_line;
use super::search::Search;

pub struct Command<'a> {
    pub(super) description: Option<&'a str>,
    pub command: &'a str,
    /// What it does and nothing else, where its agent said so. An approval still asks whether to run it.
    pub only: Option<Only<'a>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Only<'a> {
    Reads(&'a str),
    Searches(Search<'a>),
}

pub const UNDESCRIBED: &str = "Run";

impl<'a> Command<'a> {
    pub fn title(&self) -> &'a str {
        self.description.unwrap_or(UNDESCRIBED)
    }

    pub fn described(&self) -> Option<&'a str> {
        self.description
    }

    pub fn summary(&self) -> &'a str {
        first_line(self.command)
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::Call;
    use protocol::fixtures;
    use spec_link::spec;

    use super::super::{Recorded, ToolCall};

    fn drawn(command: &str, description: Option<&str>) -> (String, String) {
        let typed = protocol::capability::calls::call::Command {
            description: description.map(Into::into),
            ..fixtures::typed_command(command)
        };
        let call = Call::Command(typed);
        let ToolCall::Command(command) = ToolCall::read(Recorded::Typed(&call)) else { panic!("not a command") };
        (command.title().to_string(), command.summary().to_string())
    }

    #[spec("chats.md", "a-command-s-title-is-what-the-agent-said-it-s-doing")]
    #[test]
    fn the_title_is_what_the_agent_said_it_is_doing() {
        assert_eq!(
            drawn("cargo test\n  --workspace", Some("Run the tests")),
            ("Run the tests".into(), "cargo test".into())
        );
    }

    #[spec("chats.md", "a-command-s-title-is-what-the-agent-said-it-s-doing")]
    #[test]
    fn a_command_with_no_description_says_it_runs_something() {
        for description in [None, Some("  ")] {
            assert_eq!(drawn("ls", description).0, "Run");
        }
    }
}
