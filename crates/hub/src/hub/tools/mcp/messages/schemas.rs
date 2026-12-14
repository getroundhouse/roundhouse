use serde_json::{Value, json};

use super::{CHANGE, PROMPT};
use crate::hub::tools::mcp::files;
use crate::hub::tools::mcp::schema::{choices, in_chat, link, object, text};

const SEND: &str = "Send a prompt to another open chat in this project. Steer at the agent's next chance \
    (default) or queue for a separate turn. Both wait for open approvals and held queues. A queued prompt has \
    a link for change_chat_queue.";

const ALTER: &str = "Use a queued prompt's link from get_chat or prompt_chat in another open chat. Edit with \
    replacement text, remove, or send_now to steer. Only prompts written by a person or agent can be edited. \
    Omit text unless editing.";

pub(in crate::hub::tools::mcp) fn definitions() -> [Value; 2] {
    let status = choices(&["working", "waiting", "idle", "failed", "closed", "unknown"]);
    let prompt = in_chat("queued");
    let actions = choices(&["edit", "remove", "send_now"]);
    let chat = link("chat");
    let mut delivery = choices(&["steer", "queue"]);
    delivery["default"] = json!("steer");
    let mut input = object(&["prompt", "action"], json!({"prompt":prompt,"action":actions,"text":text()}));
    input["if"] = json!({"properties":{"action":{"const":"edit"}}});
    input["then"] = json!({"required":["text"]});
    input["else"] = json!({"not":{"required":["text"]}});
    let mut output = object(
        &["chat", "status", "delivery"],
        json!({
            "chat":chat, "status":status, "delivery":choices(&["sent","queued"]), "prompt":prompt
        }),
    );
    output["if"] = json!({"properties":{"delivery":{"const":"queued"}}});
    output["then"] = json!({"required":["prompt"]});
    output["else"] = json!({"not":{"required":["prompt"]}});
    [
        json!({
            "name": PROMPT, "title": "Message a chat",
            "description": SEND,
            "inputSchema":object(&["chat","text"], json!({"chat":chat, "text":text(), "files":files::schema(), "deliver":delivery})),
            "outputSchema":output,
            "annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":false,"openWorldHint":false}
        }),
        json!({
            "name":CHANGE, "title":"Change a chat's queue",
            "description": ALTER,
            "inputSchema":input,
            "outputSchema":object(&["chat","status","action"], json!({"chat":chat,"status":status,"action":actions})),
            "annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":false,"openWorldHint":false}
        }),
    ]
}
