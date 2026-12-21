use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::{CommandOutput, Ended};

#[derive(Clone, Copy, Debug)]
pub struct Failure<'a> {
    command: Option<&'a CommandOutput>,
    pub message: &'a str,
    pub output: &'a str,
}

impl<'a> Failure<'a> {
    pub(super) fn read(text: &'a str, source: &'a CallOutput) -> Self {
        let output = if says_what_went_wrong(source) { text } else { "" };
        let command = if let CallOutput::Command(command) = source { Some(command) } else { None };
        Self { command, message: super::first_line(output), output }
    }

    /// A timeout or stop says more than the command's exit code.
    pub fn label(&self) -> String {
        let Some(command) = self.command else { return "Error".into() };
        match command.ended {
            Ended::TimedOut => "Timed out".into(),
            Ended::Stopped => "Stopped".into(),
            Ended::Exited | Ended::Backgrounded { .. } | Ended::Unknown => {
                command.exit_code.map_or_else(|| "Error".into(), |code| format!("Exit {code}"))
            }
        }
    }
}

fn says_what_went_wrong(output: &CallOutput) -> bool {
    match output {
        // One this build doesn't know says so, as the protocol asks of a client.
        CallOutput::Command(_)
        | CallOutput::Words { .. }
        | CallOutput::Mcp { .. }
        | CallOutput::Report { .. }
        | CallOutput::Unknown => true,
        CallOutput::Lines(_)
        | CallOutput::Image { .. }
        | CallOutput::Document { .. }
        | CallOutput::Changed { .. }
        | CallOutput::Found(_)
        | CallOutput::Paths(_)
        | CallOutput::Page { .. }
        | CallOutput::WebResults { .. }
        | CallOutput::Encrypted
        | CallOutput::Backgrounded { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::command_output;

    use super::{Ended, Failure};

    #[test]
    fn a_failed_command_says_how_it_exited_and_what_it_printed() {
        let text = "ls: cannot access 'missing.rs': No such file or directory\nmore";

        let source = command_output("", Some(2), Ended::Exited);
        let failure = Failure::read(text, &source);

        assert_eq!(failure.label(), "Exit 2");
        assert_eq!(failure.message, "ls: cannot access 'missing.rs': No such file or directory");
        assert_eq!(failure.output, text);
    }

    #[test]
    fn a_tool_that_refused_says_why() {
        let source = command_output("", None, Ended::Exited);
        let failure = Failure::read("regex parse error:\n    Stop(", &source);

        assert_eq!(failure.label(), "Error");
        assert_eq!(failure.message, "regex parse error:");
    }

    /// Text that looks like an exit code isn't read as one.
    #[test]
    fn what_came_back_through_an_adapter_that_says_is_shown_as_it_is() {
        let text = "Exit code 7\n<tool_use_error>printed by the command itself</tool_use_error>";

        let source = command_output("", Some(1), Ended::Exited);
        let failure = Failure::read(text, &source);

        assert_eq!((failure.label().as_str(), failure.output), ("Exit 1", text));
    }
}
