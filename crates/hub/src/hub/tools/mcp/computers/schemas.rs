use protocol::computer::{CommandToolName, ToldState};
use serde_json::{Value, json};

use super::super::schema::object;

pub(in super::super) const LIST: &str = "list_computers";
pub(in super::super) const RUN: &str = CommandToolName::Run.name();
pub(in super::super) const WATCH: &str = CommandToolName::Watch.name();
pub(in super::super) const STOP: &str = CommandToolName::Stop.name();

pub(in super::super) fn definitions() -> [Value; 4] {
    let command =
        object(&["command_id"], json!({"command_id":{"type":"string","description":"From run_on_computer."}}));
    [
        json!({
            "name":LIST, "title":"List connected computers",
            "description":"List the connected desktops people let this hub use. Use your own shell for work in the workspace. For \"here\" or \"my computer\", pass the number from [prompt N] on the specific message in this chat. Only its sending computer has prompt_sent_from set to true. Without a number or a matching desktop, none does. Ask which computer to use if you can't identify it.",
            "inputSchema":object(&[], json!({"prompt":{"type":"integer","minimum":1,"description":"The N in [prompt N] on the message to look up."}})),
            "outputSchema":object(&["computers"], json!({"computers":{"type":"array","items":computer(true)}})),
            "annotations":{"readOnlyHint":true,"openWorldHint":false}
        }),
        json!({
            "name":RUN, "title":"Run a command on a connected computer",
            "description":"Run one shell command on a computer from list_computers, as the person using it. Use your own shell for anything in this workspace. The person has to allow it unless they already allowed commands there for this chat, so it can wait for them. This workspace's files aren't there. On macOS and Linux it runs in zsh if that's the person's login shell and in bash otherwise, with the environment their login shell sets up. If that's another shell, such as fish, run its functions and aliases with \"$SHELL\" -c. On Windows it runs in PowerShell. It takes no input, and ends after 30 minutes. Returns the result, or a command_id for get_computer_command if it needs longer.",
            "inputSchema":object(&["computer", "command", "reason"], json!({
                "computer":{"type":"string","description":"The id from list_computers."},
                "command":{"type":"string","description":"The exact command. The person sees all of it. Include no secrets."},
                "folder":{"type":"string","description":"An absolute path on that computer to run it in. Its home folder if left out."},
                "reason":{"type":"string","description":"One short sentence for the person on what this is for."}
            })),
            "outputSchema":ran(),
            "annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":false,"openWorldHint":true}
        }),
        json!({
            "name":WATCH, "title":"Wait for a command on a connected computer",
            "description":"Wait for a command from run_on_computer and get its result. Call it again if the command is still running or the person hasn't answered. A result is kept for 15 minutes after the command ends.",
            "inputSchema":command, "outputSchema":ran(),
            "annotations":{"readOnlyHint":true,"openWorldHint":false}
        }),
        json!({
            "name":STOP, "title":"Stop a command on a connected computer",
            "description":"Stop a command from run_on_computer, and everything it started, or withdraw it if the person hasn't answered. Returns any output so far.",
            "inputSchema":command, "outputSchema":ran(),
            "annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":true,"openWorldHint":false}
        }),
    ]
}

fn computer(described: bool) -> Value {
    let mut properties = json!({"id":{"type":"string"},"name":{"type":"string"}});
    if !described {
        return object(&["id", "name"], properties);
    }
    properties["prompt_sent_from"] = json!({"type":"boolean"});
    object(&["id", "name", "prompt_sent_from"], properties)
}

fn ran() -> Value {
    let text = json!({"type":"string"});
    object(
        &["command_id", "computer", "command", "state", "message"],
        json!({
            "command_id":text, "computer":computer(false), "command":text, "folder":text,
            "state":{"type":"string","enum":ToldState::ALL},
            "message":text, "code":text, "exit_code":{"type":"integer"}, "stdout":text, "stderr":text,
            "truncated":{"type":"boolean","description":"Only the end of the output is here."}
        }),
    )
}
