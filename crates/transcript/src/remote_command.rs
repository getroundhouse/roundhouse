//! What the chat says of a command on a connected computer, all of it from the command's own item.

use std::borrow::Cow;

use protocol::client::reader::{Command, CommandState, Ended};
use protocol::computer::Refusal;
use protocol::event::CommandEnd;

use crate::calls::first_line;

const DIDNT_RUN: &str = "Didn’t run";

/// How it went, for the line under the command's.
#[derive(Debug, PartialEq, Eq)]
pub enum Went<'a> {
    /// It ran, or nothing says otherwise yet.
    Well,
    Denied,
    Badly(Cow<'static, str>, Cow<'a, str>),
}

pub fn title(command: &Command) -> String {
    let verb = match &command.state {
        CommandState::Starting | CommandState::Asked { .. } | CommandState::Unknown => "Run",
        CommandState::Running => "Running",
        CommandState::Ended(ended) => match ended.end {
            CommandEnd::Exited { .. } | CommandEnd::TimedOut => "Ran",
            CommandEnd::Stopped => "Stopped",
            CommandEnd::CalledOff
            | CommandEnd::Refused { .. }
            | CommandEnd::LaunchFailed { .. }
            | CommandEnd::Lost { .. }
            | CommandEnd::Unknown => "Run",
        },
    };
    format!("{verb} on {}", command.on.name)
}

/// For one whose output is all here, even if it printed nothing.
pub fn finished(command: &Command) -> Option<&Ended> {
    let CommandState::Ended(ended) = &command.state else { return None };
    matches!(ended.end, CommandEnd::Exited { .. } | CommandEnd::TimedOut | CommandEnd::Stopped).then_some(ended)
}

/// What it printed, when that's short enough to go on its line.
pub fn result(command: &Command) -> Option<&str> {
    let CommandState::Ended(ended) = &command.state else { return None };
    ended.quoted.as_deref().filter(|_| ended.end == CommandEnd::Exited { status: 0 })
}

pub fn went(command: &Command) -> Went<'_> {
    let CommandState::Ended(ended) = &command.state else { return Went::Well };
    let badly = |label: &'static str, why: &'static str| Went::Badly(label.into(), why.into());
    match &ended.end {
        CommandEnd::Exited { status: 0 } | CommandEnd::Stopped => Went::Well,
        CommandEnd::Exited { status } => {
            Went::Badly(format!("Exit {status}").into(), ended.quoted.as_deref().unwrap_or_default().into())
        }
        CommandEnd::TimedOut => badly("Timed out", "It was stopped after 30 minutes."),
        CommandEnd::CalledOff => badly(DIDNT_RUN, "It was stopped before it started."),
        CommandEnd::LaunchFailed { why } => {
            Went::Badly(DIDNT_RUN.into(), format!("It couldn’t start: {}", first_line(why)).into())
        }
        CommandEnd::Refused { refusal: Refusal::Declined } => Went::Denied,
        // The computer says the folder just before the person is asked.
        CommandEnd::Refused { refusal: Refusal::NotConnected } if command.folder.is_some() => {
            badly(DIDNT_RUN, "Disconnected before approval")
        }
        CommandEnd::Refused { refusal: Refusal::NotConnected } => badly(DIDNT_RUN, "That computer isn’t connected"),
        CommandEnd::Refused { refusal: Refusal::AccessOff | Refusal::TargetChanged } => {
            badly(DIDNT_RUN, "Access to that computer was turned off")
        }
        CommandEnd::Refused { refusal: Refusal::Expired } => badly(DIDNT_RUN, "The request expired"),
        CommandEnd::Refused { refusal } => Went::Badly(DIDNT_RUN.into(), refusal.to_string().into()),
        CommandEnd::Lost { started: true } => badly("Connection lost", "The command started. Its result is unknown."),
        CommandEnd::Lost { started: false } => {
            badly("Connection lost", "The command may have run. Check before trying again.")
        }
        CommandEnd::Unknown => badly("Unknown result", "How the command ended isn’t known."),
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::reader::{Command, CommandState, Ended, ItemId};
    use protocol::computer::Refusal;
    use protocol::event::CommandEnd;
    use protocol::model::{ClientDevice, Seq};

    use super::{Went, finished, result, title, went};

    fn command(state: CommandState) -> Command {
        Command {
            id: "c".into(),
            on: ClientDevice { id: "mini".into(), name: "Mac mini".into() },
            command: "xcodebuild -version".into(),
            folder: Some("/Users/ada".into()),
            state,
        }
    }

    fn ended(end: CommandEnd, quoted: Option<&str>) -> Command {
        let source = ItemId { seq: Seq::new(2), member: 0 };
        let ended = Ended { source, end, quoted: quoted.map(Into::into), output: String::new(), truncated: false };
        command(CommandState::Ended(Box::new(ended)))
    }

    fn badly(label: &'static str, why: &'static str) -> Went<'static> {
        Went::Badly(label.into(), why.into())
    }

    #[test]
    fn only_a_command_its_computer_started_says_it_is_running() {
        let on = |state| title(&command(state));

        assert_eq!(on(CommandState::Running), "Running on Mac mini");
        for state in [CommandState::Starting, CommandState::Asked { approval: "a".into() }, CommandState::Unknown] {
            assert_eq!(on(state), "Run on Mac mini");
        }
    }

    #[test]
    fn a_command_that_ran_says_where_and_a_short_result() {
        let ran = ended(CommandEnd::Exited { status: 0 }, Some("Xcode 26.1"));
        let failed = ended(CommandEnd::Exited { status: 65 }, Some("No such scheme"));

        assert_eq!(
            (title(&ran).as_str(), result(&ran), went(&ran)),
            ("Ran on Mac mini", Some("Xcode 26.1"), Went::Well)
        );
        assert_eq!((title(&failed).as_str(), result(&failed)), ("Ran on Mac mini", None));
        assert_eq!(went(&failed), badly("Exit 65", "No such scheme"));
        assert!(finished(&ran).is_some(), "it can say it printed nothing");
    }

    #[test]
    fn a_command_that_never_ran_says_why() {
        let refused = |refusal| ended(CommandEnd::Refused { refusal }, None);
        let away = Command { folder: None, ..refused(Refusal::NotConnected) };

        assert_eq!(title(&refused(Refusal::Declined)), "Run on Mac mini");
        assert_eq!(went(&refused(Refusal::Declined)), Went::Denied);
        assert_eq!(went(&refused(Refusal::NotConnected)), badly("Didn’t run", "Disconnected before approval"));
        assert_eq!(went(&away), badly("Didn’t run", "That computer isn’t connected"));
        assert_eq!(went(&refused(Refusal::AccessOff)), badly("Didn’t run", "Access to that computer was turned off"));
        let called_off = ended(CommandEnd::CalledOff, None);
        assert_eq!(went(&called_off), badly("Didn’t run", "It was stopped before it started."));
        assert!(finished(&called_off).is_none());
    }

    #[test]
    fn losing_the_computer_says_whether_the_command_had_started() {
        let lost = |started| ended(CommandEnd::Lost { started }, None);

        assert_eq!(went(&lost(true)), badly("Connection lost", "The command started. Its result is unknown."));
        assert_eq!(
            went(&lost(false)),
            badly("Connection lost", "The command may have run. Check before trying again.")
        );
    }
}
