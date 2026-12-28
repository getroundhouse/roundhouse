//! An agent's call about a command on a connected computer. The hub records each command as a separate item, so a call
//! has a row only when it came back without one.

use std::borrow::Cow;

use protocol::capability::calls::{Call, CallOutput};
use protocol::client::reader::Reply;
use protocol::computer::{CommandTold, CommandToolName, Refusal};
use protocol::worker::TOOLS_SERVER;
use serde_json::Value;

use super::answer::Answer;
use super::labels::{first_line, str_field};
use super::receipts;

pub struct CommandCall<'a> {
    tool: CommandToolName,
    input: &'a Value,
    failure: Option<&'a str>,
}

/// `None` for a call of another server or tool.
pub(super) fn tool_of(call: &Call) -> Option<CommandToolName> {
    let Call::Mcp { server, tool, .. } = call else { return None };
    CommandToolName::named(tool).filter(|_| server.as_str() == TOOLS_SERVER)
}

/// Nothing says so before the call comes back, or when it worked. One that failed may have been for a command that
/// did run, and then its answer names it.
pub(super) fn has_its_item(reply: Option<&Reply>) -> bool {
    reply.is_none_or(|reply| reply.denied.is_none() && (!reply.is_error || command_told(&reply.output).is_some()))
}

/// The command an answer names.
pub fn command_told(output: &CallOutput) -> Option<CommandTold> {
    serde_json::from_str(receipts::answered(output)?).ok()
}

impl<'a> CommandCall<'a> {
    pub fn of<Image>(call: &'a Call, answer: Option<&'a Answer<'_, Image>>) -> Option<Self> {
        let tool = tool_of(call)?;
        let Call::Mcp { input, .. } = call else { return None };
        Some(Self { tool, input, failure: answer.and_then(Answer::failure).map(|failure| failure.output) })
    }

    pub fn title(&self) -> &'static str {
        match self.tool {
            CommandToolName::Run => "Run on another computer",
            CommandToolName::Watch => "Wait for a command",
            CommandToolName::Stop => "Stop a command",
        }
    }

    pub fn command(&self) -> Option<&'a str> {
        str_field(self.input, "command").map(str::trim)
    }

    /// What to call the failure, and why. It can be a refusal before anything ran, or a reply lost after the command
    /// did.
    pub fn failure(&self) -> Option<(&'static str, Cow<'a, str>)> {
        let why = self.failure?;
        let error = serde_json::from_str::<Value>(why).unwrap_or_default();
        let refused = match str_field(&error, "code") {
            Some("invalid_input" | "refused") => true,
            Some(code) => !matches!(
                serde_json::from_value::<Refusal>(Value::from(code)),
                Err(_) | Ok(Refusal::OutcomeUnknown | Refusal::Unknown)
            ),
            None => false,
        };
        let label = if self.tool == CommandToolName::Run && refused { "Didn’t run" } else { "Unknown result" };
        let message =
            str_field(&error, "message").map_or_else(|| Cow::Borrowed(first_line(why)), |s| Cow::Owned(s.to_owned()));
        Some((label, message))
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use protocol::capability::calls::output::McpContent;
    use protocol::capability::calls::{Call, CallOutput};
    use protocol::client::reader::{ItemId, Reply};
    use protocol::computer::CommandToolName;
    use protocol::event::Denied;
    use protocol::model::Seq;
    use serde_json::{Value, json};

    use super::super::answer::{Answer, Prepared};
    use super::super::shown_by_another_item;
    use super::CommandCall;

    fn call(tool: CommandToolName) -> Call {
        let input = json!({ "computer": "mini", "command": "make", "reason": "Build" });
        Call::Mcp { server: "roundhouse".into(), tool: tool.name().into(), input }
    }

    fn reply(is_error: bool, answer: &Value) -> Reply {
        let content = vec![McpContent::Text { text: answer.to_string() }];
        let output = CallOutput::Mcp { content, structured: None, summary: None };
        Reply { source: ItemId { seq: Seq::new(2), member: 0 }, output, is_error, denied: None, images: Vec::new() }
    }

    fn failed(tool: CommandToolName, why: &Value) -> (&'static str, String) {
        let (call, reply) = (call(tool), reply(true, why));
        assert!(!shown_by_another_item(&call, Some(&reply)));
        let answer = Answer::<()>::new(true, None, false, Rc::new(Prepared::owned(&reply.output)), Vec::new());
        let (label, why) = CommandCall::of(&call, Some(&answer)).unwrap().failure().unwrap();
        (label, why.into_owned())
    }

    #[test]
    fn a_call_shows_only_when_it_came_back_without_a_command() {
        let told = json!({
            "command_id": "c", "computer": { "id": "mini", "name": "Mac mini" }, "command": "make",
            "state": "didnt_run", "message": "The person said no.", "code": "declined",
        });
        let run = call(CommandToolName::Run);
        let shown = |reply: Option<&Reply>| !shown_by_another_item(&run, reply);
        let denied = Reply { denied: Some(Denied::default()), ..reply(true, &json!("No")) };

        assert!(!shown(None), "the command's item comes first");
        assert!(!shown(Some(&reply(false, &told))));
        assert!(!shown(Some(&reply(true, &told))), "the command says it was denied");
        assert!(shown(Some(&denied)), "the call never reached the hub");
        assert!(shown(Some(&reply(true, &json!({ "code": "busy", "message": "Too many requests." })))));
    }

    #[test]
    fn a_failed_call_says_whether_the_command_could_have_run() {
        let unconfirmed = json!({ "code": "unconfirmed", "message": "A change may have succeeded." });
        let missing = json!({ "code": "unknown_command", "message": "Its result is no longer kept." });
        let busy = json!({ "code": "busy", "message": "That computer is handling too many requests." });
        let failed = |tool, why| failed(tool, &why);

        assert_eq!(
            failed(CommandToolName::Run, unconfirmed),
            ("Unknown result", "A change may have succeeded.".to_owned())
        );
        assert_eq!(
            failed(CommandToolName::Watch, missing),
            ("Unknown result", "Its result is no longer kept.".to_owned())
        );
        assert_eq!(
            failed(CommandToolName::Run, busy),
            ("Didn’t run", "That computer is handling too many requests.".to_owned())
        );
    }
}
