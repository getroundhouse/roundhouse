use protocol::capability::calls::call::{Command, CommandPart};

pub const UNDESCRIBED: &str = "Run";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presentation<'a> {
    Command,
    Read(&'a str),
    Search { pattern: &'a str, path: Option<&'a str> },
}

/// A background command needs its status. Output in passages keeps its exact
/// lines even after loading, so that a search can reveal the selected bytes.
pub fn presentation(command: &Command, background: bool, chunked: bool) -> Presentation<'_> {
    if background || chunked {
        return Presentation::Command;
    }
    let mut parts = command.parts.iter().map(|part| match part {
        CommandPart::Read { path } => Presentation::Read(path),
        CommandPart::Search { pattern: Some(pattern), path } => Presentation::Search { pattern, path: path.as_deref() },
        CommandPart::Search { pattern: None, .. } | CommandPart::List { .. } | CommandPart::Other => {
            Presentation::Command
        }
    });
    let first = parts.next().unwrap_or(Presentation::Command);
    if parts.all(|part| part == first) { first } else { Presentation::Command }
}

pub fn title(command: &Command) -> &str {
    command.described().unwrap_or(UNDESCRIBED)
}

#[cfg(test)]
mod tests {
    use protocol::fixtures;

    fn drawn(command: &str, description: Option<&str>) -> (String, String) {
        let typed = protocol::capability::calls::call::Command {
            description: description.map(Into::into),
            ..fixtures::typed_command(command)
        };
        (super::title(&typed).to_string(), crate::calls::first_line(&typed.command).to_string())
    }

    #[test]
    fn the_title_is_what_the_agent_said_it_is_doing() {
        assert_eq!(
            drawn("cargo test\n  --workspace", Some("Run the tests")),
            ("Run the tests".into(), "cargo test".into())
        );
    }

    #[test]
    fn a_command_with_no_description_says_it_runs_something() {
        for description in [None, Some("  ")] {
            assert_eq!(drawn("ls", description).0, "Run");
        }
    }
}
