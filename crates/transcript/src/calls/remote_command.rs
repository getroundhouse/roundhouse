//! A command an agent runs on a connected computer. The hub's answer names the computer and says how the command
//! stands, so a chat reads those from it, and only the command from the call.

use std::borrow::Cow;

use protocol::capability::calls::Call;
use protocol::computer::{CommandTold, CommandToolName, Refusal, ToldState};
use protocol::worker::TOOLS_SERVER;
use serde_json::Value;

use super::answer::Answer;
use super::labels::{first_line, str_field};

/// The most a line shows of what a command printed.
const RESULT_CHARS: usize = 60;
const SOMEWHERE: &str = "another computer";

pub struct RemoteCommand<'a> {
    pub tool: CommandToolName,
    input: &'a Value,
    told: Option<&'a CommandTold>,
    failure: Option<&'a str>,
}

/// How it went, for the line under the call's.
#[derive(Debug, PartialEq, Eq)]
pub enum Went<'a> {
    /// It ran, or nothing says otherwise yet.
    Well,
    Denied,
    Badly(Cow<'static, str>, Cow<'a, str>),
}

impl<'a> RemoteCommand<'a> {
    /// `None` for a call of another server or tool.
    pub fn of<Image>(call: &'a Call, answer: Option<&'a Answer<'_, Image>>) -> Option<Self> {
        let Call::Mcp { server, tool, input } = call else { return None };
        let tool = CommandToolName::named(tool).filter(|_| server.as_str() == TOOLS_SERVER)?;
        let told = answer.and_then(Answer::command_told);
        let failure = answer.filter(|_| told.is_none()).and_then(Answer::failure).map(|failure| failure.output);
        Some(Self { tool, input, told, failure })
    }

    /// The computer it's on, by its ID.
    pub fn computer(&self) -> Option<&'a str> {
        self.told.map(|told| told.computer.id.as_str()).or_else(|| str_field(self.input, "computer"))
    }

    /// Once the hub has answered.
    pub fn computer_name(&self) -> Option<&'a str> {
        self.told.map(|told| told.computer.name.as_str())
    }

    pub fn command(&self) -> &'a str {
        let command = self.told.map(|told| told.command.as_str()).or_else(|| str_field(self.input, "command"));
        command.unwrap_or_default().trim()
    }

    /// Where the agent asked for it to run, if it said.
    pub fn asked_folder(&self) -> Option<&'a str> {
        str_field(self.input, "folder")
    }

    /// Where it ran, once the computer has said.
    pub fn folder(&self) -> Option<&'a str> {
        self.told?.folder.as_deref()
    }

    /// Everything it printed that was kept.
    pub fn output(&self) -> Option<Cow<'a, str>> {
        let told = self.told?;
        Some(match (told.stdout.as_str(), told.stderr.as_str()) {
            ("", printed) | (printed, "") => Cow::Borrowed(printed),
            (out, err) => Cow::Owned(format!("{}\n{err}", out.trim_end_matches('\n'))),
        })
    }

    pub fn is_truncated(&self) -> bool {
        self.told.is_some_and(|told| told.truncated)
    }

    /// Whether it has ended, so what it printed is all there is.
    pub fn has_ended(&self) -> bool {
        self.told.is_some_and(|told| match told.state {
            ToldState::Finished | ToldState::Stopped | ToldState::TimedOut => true,
            ToldState::Starting
            | ToldState::WaitingForPerson
            | ToldState::Running
            | ToldState::DidntRun
            | ToldState::Unknown => false,
        })
    }

    /// The computer it's to run on, by its ID, while the person can still be asked about it.
    pub fn awaited_on(&self) -> Option<&'a str> {
        let waits = match self.told.map(|told| told.state) {
            None => self.failure.is_none(),
            Some(state) => matches!(state, ToldState::Starting | ToldState::WaitingForPerson),
        };
        self.computer().filter(|_| waits && self.tool == CommandToolName::Run)
    }

    /// `known` is what the chat calls the computer until the answer names it, and `asking` whether the person is being
    /// asked to allow it.
    pub fn title(&self, known: Option<&str>, asking: bool) -> String {
        let on = self.told.map(|told| told.computer.name.as_str()).or(known).unwrap_or(SOMEWHERE);
        let Some(told) = self.told else {
            return match self.tool {
                CommandToolName::Run if asking || self.failure.is_some() => format!("Run on {on}"),
                CommandToolName::Run => format!("Running on {on}"),
                CommandToolName::Watch => "Wait for a command".into(),
                CommandToolName::Stop => "Stop a command".into(),
            };
        };
        match (told.state, self.tool) {
            (ToldState::Finished | ToldState::TimedOut, _) => format!("Ran on {on}"),
            (ToldState::Stopped, _) => format!("Stopped on {on}"),
            (ToldState::Running, CommandToolName::Run) => format!("Started on {on}"),
            (ToldState::Running, CommandToolName::Watch | CommandToolName::Stop) => format!("Still running on {on}"),
            (ToldState::Starting | ToldState::WaitingForPerson | ToldState::DidntRun | ToldState::Unknown, _) => {
                format!("Run on {on}")
            }
        }
    }

    /// What it printed, when that's short enough to go on its line.
    pub fn result(&self) -> Option<&'a str> {
        let told = self.told.filter(|told| told.exit_code == Some(0) && told.stderr.is_empty())?;
        let printed = told.stdout.trim();
        let short = !printed.is_empty() && !printed.contains('\n') && printed.chars().count() <= RESULT_CHARS;
        short.then_some(printed)
    }

    pub fn went(&self) -> Went<'a> {
        let Some(told) = self.told else {
            return self.failure.map_or(Went::Well, |why| failed_call(self.tool, why));
        };
        let badly = |label: &'static str, why: &'static str| Went::Badly(label.into(), why.into());
        match (told.state, told.code) {
            (ToldState::Finished, _) if told.exit_code.is_some_and(|status| status != 0) => {
                let printed = [&told.stderr, &told.stdout].map(|printed| first_line(printed));
                let status = told.exit_code.unwrap_or_default();
                Went::Badly(format!("Exit {status}").into(), printed[usize::from(printed[0].is_empty())].into())
            }
            (
                ToldState::Starting
                | ToldState::WaitingForPerson
                | ToldState::Running
                | ToldState::Finished
                | ToldState::Stopped,
                _,
            ) => Went::Well,
            (ToldState::TimedOut, _) => badly("Timed out", "It was stopped after 30 minutes."),
            (ToldState::DidntRun, Some(Refusal::Declined)) => Went::Denied,
            // The folder is the last thing the computer says before the person is asked.
            (ToldState::DidntRun, Some(Refusal::NotConnected)) if told.folder.is_some() => {
                badly("Didn’t run", "Disconnected before approval")
            }
            (ToldState::DidntRun, Some(Refusal::NotConnected)) => badly("Didn’t run", "That computer isn’t connected"),
            (ToldState::DidntRun, Some(Refusal::AccessOff | Refusal::TargetChanged)) => {
                badly("Didn’t run", "Access to that computer was turned off")
            }
            (ToldState::DidntRun, Some(Refusal::Expired)) => badly("Didn’t run", "The request expired"),
            (ToldState::DidntRun, _) => Went::Badly("Didn’t run".into(), first_line(&told.message).into()),
            (ToldState::Unknown, Some(Refusal::OutcomeUnknown)) => {
                // Only the hub knows whether the computer confirmed a start before the connection went away.
                Went::Badly("Connection lost".into(), first_line(&told.message).into())
            }
            (ToldState::Unknown, _) => badly("Unknown result", "How the command ended isn’t known."),
        }
    }
}

/// A failed call can be a refusal before dispatch or a lost reply after the command ran.
fn failed_call(tool: CommandToolName, why: &str) -> Went<'_> {
    let error = serde_json::from_str::<Value>(why).unwrap_or_default();
    let refused = match str_field(&error, "code") {
        Some("invalid_input" | "refused") => true,
        Some(code) => !matches!(
            serde_json::from_value::<Refusal>(Value::from(code)),
            Err(_) | Ok(Refusal::OutcomeUnknown | Refusal::Unknown)
        ),
        None => false,
    };
    let label = if tool == CommandToolName::Run && refused { "Didn’t run" } else { "Unknown result" };
    let message =
        str_field(&error, "message").map_or_else(|| Cow::Borrowed(first_line(why)), |s| Cow::Owned(s.to_owned()));
    Went::Badly(label.into(), message)
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;
    use std::rc::Rc;

    use protocol::capability::calls::output::McpContent;
    use protocol::capability::calls::{Call, CallOutput};
    use protocol::computer::CommandToolName;
    use serde_json::{Value, json};

    use super::super::Prepared;
    use super::super::answer::Answer;
    use super::{RemoteCommand, Went};

    struct Drawn {
        title: String,
        result: Option<String>,
        output: Option<String>,
        went: Went<'static>,
    }

    fn drawn(tool: CommandToolName, input: Value, answer: Option<(bool, Value)>) -> Drawn {
        let call = Call::Mcp { server: "roundhouse".into(), tool: tool.name().into(), input };
        let answer = answer.map(|(is_error, answer)| {
            let content = vec![McpContent::Text { text: answer.to_string() }];
            let output = CallOutput::Mcp { content, structured: None, summary: None };
            Answer::<()>::new(is_error, None, false, Rc::new(Prepared::owned(&output)), Vec::new())
        });
        let command = RemoteCommand::of(&call, answer.as_ref()).unwrap();
        let went = match command.went() {
            Went::Well => Went::Well,
            Went::Denied => Went::Denied,
            Went::Badly(label, why) => Went::Badly(label, Cow::Owned(why.into_owned())),
        };
        let title = command.title(None, false);
        Drawn {
            title,
            result: command.result().map(str::to_owned),
            output: command.output().map(Cow::into_owned),
            went,
        }
    }

    fn told(state: &str, more: &Value) -> Value {
        let mut told = json!({
            "command_id": "c", "computer": { "id": "mini", "name": "Mac mini" }, "command": "xcodebuild -version",
            "folder": "/Users/ada", "state": state, "message": "It was stopped before it started.",
        });
        told.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        told
    }

    fn ran(is_error: bool, state: &str, more: &Value) -> Drawn {
        let input = json!({ "computer": "mini", "command": "xcodebuild -version", "reason": "Check" });
        drawn(CommandToolName::Run, input, Some((is_error, told(state, more))))
    }

    fn badly(label: &'static str, why: &'static str) -> Went<'static> {
        Went::Badly(label.into(), why.into())
    }

    #[test]
    fn a_command_that_ran_says_where_and_a_short_result() {
        let short = ran(false, "finished", &json!({ "exit_code": 0, "stdout": "Xcode 26.1\n" }));
        let long = ran(false, "finished", &json!({ "exit_code": 0, "stdout": "one\ntwo\n", "stderr": "warning\n" }));

        assert_eq!((short.title.as_str(), short.result.as_deref()), ("Ran on Mac mini", Some("Xcode 26.1")));
        assert_eq!((long.result, long.output.as_deref()), (None, Some("one\ntwo\nwarning\n")));
        assert_eq!((short.went, long.went), (Went::Well, Went::Well));
    }

    #[test]
    fn a_command_that_failed_or_never_ran_says_why() {
        let failed = ran(false, "finished", &json!({ "exit_code": 65, "stderr": "\nNo such scheme\nmore" }));
        let refused = |code: &str| ran(true, "didnt_run", &json!({ "code": code }));

        assert_eq!((failed.title.as_str(), failed.went), ("Ran on Mac mini", badly("Exit 65", "No such scheme")));
        assert_eq!((refused("declined").title.as_str(), refused("declined").went), ("Run on Mac mini", Went::Denied));
        assert_eq!(refused("not_connected").went, badly("Didn’t run", "Disconnected before approval"));
        assert_eq!(refused("access_off").went, badly("Didn’t run", "Access to that computer was turned off"));
        assert_eq!(refused("later").went, badly("Didn’t run", "It was stopped before it started."));
    }

    #[test]
    fn losing_a_reply_doesnt_say_whether_the_command_ran() {
        let lost = |message: &str| ran(true, "unknown", &json!({ "code": "outcome_unknown", "message": message }));
        let unconfirmed_start = protocol::computer::Refusal::OutcomeUnknown.to_string();
        let started = "The command started. Its result is unknown.";
        let unconfirmed = json!({ "code": "unconfirmed", "message": "A change may have succeeded." });
        let run = drawn(CommandToolName::Run, json!({"computer": "mini"}), Some((true, unconfirmed)));
        let missing = json!({ "code": "unknown_command", "message": "Its result is no longer kept." });
        let watch = drawn(CommandToolName::Watch, json!({"command_id": "c"}), Some((true, missing)));

        assert_eq!(
            lost(&unconfirmed_start).went,
            badly("Connection lost", "The command may have run. Check before trying again.")
        );
        assert_eq!(lost(started).went, badly("Connection lost", started));
        assert_eq!(run.went, badly("Unknown result", "A change may have succeeded."));
        assert_eq!(watch.went, badly("Unknown result", "Its result is no longer kept."));
    }

    #[test]
    fn a_command_not_done_yet_says_how_far_it_had_got() {
        let input = || json!({ "computer": "mini", "command": "make", "reason": "Build" });
        let call = Call::Mcp { server: "roundhouse".into(), tool: "run_on_computer".into(), input: input() };
        let running = RemoteCommand::of::<()>(&call, None).unwrap();

        assert_eq!(running.title(Some("Mac mini"), true), "Run on Mac mini", "while the person is asked");
        assert_eq!(running.title(Some("Mac mini"), false), "Running on Mac mini");
        assert_eq!(running.title(None, false), "Running on another computer");
        assert_eq!((running.computer(), running.command()), (Some("mini"), "make"));
        assert_eq!(ran(false, "running", &json!({})).title, "Started on Mac mini");
        assert_eq!(ran(false, "waiting_for_person", &json!({})).title, "Run on Mac mini");
        let id = || json!({ "command_id": "c" });
        let watching = |state| drawn(CommandToolName::Watch, id(), Some((false, told(state, &json!({})))));
        assert_eq!(watching("running").title, "Still running on Mac mini");
        assert_eq!(watching("finished").title, "Ran on Mac mini");
        assert_eq!(drawn(CommandToolName::Stop, id(), None).title, "Stop a command");
    }

    #[test]
    fn a_call_the_hub_refused_outright_says_so() {
        let input = json!({ "computer": "mini", "command": "make", "reason": "Build" });
        let why = json!({ "code": "busy", "message": "That computer is handling too many requests." });

        let refused = drawn(CommandToolName::Run, input, Some((true, why)));

        assert_eq!(refused.title, "Run on another computer");
        assert_eq!(refused.went, badly("Didn’t run", "That computer is handling too many requests."));
    }
}
