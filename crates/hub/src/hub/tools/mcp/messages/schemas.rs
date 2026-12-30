use serde_json::{Value, json};

use super::{CHANGE, PROMPT};
use crate::hub::tools::mcp::files;
use crate::hub::tools::mcp::schema::{choices, link, nonnegative, object, text};

const SEND: &str = "Send a prompt to another open chat on this hub. Steer at the agent's next chance \
    (default) or queue for a separate turn. Steering resumes a stopped chat. For a queued prompt, use \
    chat and queued_prompt_id together with change_chat_queue.";

const ALTER: &str = "Use chat and queued_prompt_id from get_chat or prompt_chat to change another open chat’s queue. Edit with \
    replacement text, remove, or send_now to steer. Only prompts written by a person or agent can be edited. \
    For edits, pass text and the revision from get_chat. Omitting revision assumes the original text (revision 0). \
    Omit both fields for other actions.";

pub(in crate::hub::tools::mcp) fn definitions() -> [Value; 2] {
    let status = choices(&["working", "waiting", "idle", "failed", "closed", "unknown"]);
    let id = json!({"type":"string", "minLength":1});
    let actions = choices(&["edit", "remove", "send_now"]);
    let chat = link("chat");
    let mut delivery = choices(&["steer", "queue"]);
    delivery["default"] = json!("steer");
    let mut input = object(
        &["chat", "queued_prompt_id", "action"],
        json!({"chat":chat,"queued_prompt_id":id,"action":actions,"text":text(),"revision":nonnegative()}),
    );
    input["if"] = json!({"properties":{"action":{"const":"edit"}}});
    input["then"] = json!({"required":["text"]});
    input["else"] = json!({"not":{"anyOf":[{"required":["text"]},{"required":["revision"]}]}});
    let mut output = object(
        &["chat", "status", "delivery"],
        json!({
            "chat":chat, "status":status,"follow_id":text(), "delivery":choices(&["sent","queued"]), "queued_prompt_id":id
        }),
    );
    output["if"] = json!({"properties":{"delivery":{"const":"queued"}}});
    output["then"] = json!({"required":["queued_prompt_id"]});
    output["else"] = json!({"not":{"required":["queued_prompt_id"]}});
    [
        json!({
            "name": PROMPT, "title": "Message a chat",
            "description": SEND,
            "inputSchema":object(&["chat","text"], json!({"chat":chat, "text":text(), "files":files::schema(), "deliver":delivery,"follow":super::super::follows::option()})),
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
