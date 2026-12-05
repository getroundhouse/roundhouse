use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::Ended;
use protocol::event::ContentBlock;

#[derive(Clone, Copy, Debug)]
pub struct Failure<'a> {
    pub ended: Option<Ending>,
    pub message: &'a str,
    pub output: &'a str,
}

/// The client's type rather than the protocol's [`Ended`], so a [`Failure`] stays a copy that borrows only its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    Exited(i32),
    TimedOut,
    Stopped,
}

impl<'a> Failure<'a> {
    pub fn read(text: &'a str, form: ResultForm) -> Self {
        let output = if form.says { text } else { "" };
        Self { ended: form.ended, message: super::first_line(output), output }
    }

    pub fn label(&self) -> String {
        match self.ended {
            Some(Ending::Exited(code)) => format!("Exit {code}"),
            Some(Ending::TimedOut) => "Timed out".to_string(),
            Some(Ending::Stopped) => "Stopped".to_string(),
            None => "Error".to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResultForm {
    ended: Option<Ending>,
    /// Whether its text says what went wrong, rather than what the call would have done, such as a patch's files.
    says: bool,
}

impl ResultForm {
    pub(super) fn of(block: &ContentBlock) -> Option<Self> {
        let ContentBlock::CallResult { output, .. } = block else { return None };
        Some(Self { ended: ending(output), says: says_what_went_wrong(output) })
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

/// A timeout or a stop says more than any exit code the command has.
fn ending(output: &CallOutput) -> Option<Ending> {
    let CallOutput::Command(command) = output else { return None };
    match command.ended {
        Ended::TimedOut => Some(Ending::TimedOut),
        Ended::Stopped => Some(Ending::Stopped),
        Ended::Exited | Ended::Backgrounded { .. } | Ended::Unknown => command.exit_code.map(Ending::Exited),
    }
}

#[cfg(test)]
mod tests {
    use super::{Ending, Failure, ResultForm};

    fn alone(exit_code: Option<i32>) -> ResultForm {
        ResultForm { ended: exit_code.map(Ending::Exited), says: true }
    }

    #[spec_link::spec("chats/tool-calls.md", "a-call-that-failed-says-so-before-you-open-it")]
    #[test]
    fn a_failed_command_says_how_it_exited_and_what_it_printed() {
        let text = "ls: cannot access 'missing.rs': No such file or directory\nmore";

        let failure = Failure::read(text, alone(Some(2)));

        assert_eq!(failure.label(), "Exit 2");
        assert_eq!(failure.message, "ls: cannot access 'missing.rs': No such file or directory");
        assert_eq!(failure.output, text);
    }

    #[spec_link::spec("chats/tool-calls.md", "a-call-that-failed-says-so-before-you-open-it")]
    #[test]
    fn a_tool_that_refused_says_why() {
        let failure = Failure::read("regex parse error:\n    Stop(", alone(None));

        assert_eq!(failure.label(), "Error");
        assert_eq!(failure.message, "regex parse error:");
    }

    /// Text that looks like an exit code isn't read as one.
    #[spec_link::spec("chats/tool-calls.md", "everything-a-tool-sent-back-to-the-agent-can-be-seen-in-the-chat")]
    #[test]
    fn what_came_back_through_an_adapter_that_says_is_shown_as_it_is() {
        let text = "Exit code 7\n<tool_use_error>printed by the command itself</tool_use_error>";

        let failure = Failure::read(text, alone(Some(1)));

        assert_eq!((failure.label().as_str(), failure.output), ("Exit 1", text));
    }
}
