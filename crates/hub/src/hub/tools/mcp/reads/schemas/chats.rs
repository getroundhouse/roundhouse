use protocol::worker::reads::{MOST_CALL_CHARS, MOST_FAILURE_CHARS};
use serde_json::{Value, json};

use super::fields::{chat_input, definition, sender, starter};
use crate::hub::tools::mcp::proposals;
use crate::hub::tools::mcp::schema::{choices, flag, link, nonempty, object, positive, text, timestamp, until};

pub(in crate::hub::tools::mcp::reads) fn chat() -> Value {
    definition(
        "get_chat",
        "Get chat",
        "Reads a chat's status, who started it, pending decisions in full, queued prompts and active follows. \
         If it failed, includes why. Use get_transcript for the conversation.",
        object(&[], json!({"chat":chat_input()})),
        chat_schema(Chat::Detail),
    )
}

#[derive(Clone, Copy)]
pub(super) enum Chat {
    InList,
    InWorkspace,
    Detail,
}

pub(super) fn chat_schema(view: Chat) -> Value {
    let mut status = vec!["working", "waiting", "idle", "failed"];
    let mut required = vec!["chat", "agent", "status"];
    let mut rules = vec![json!({
        "if":{"properties":{"status":{"const":"waiting"}},"required":["status"]},"then":{"required":["waiting_on"]}
    })];
    let background = background();
    let mut fields = json!({
        "chat":link("chat"), "title":text(), "agent":choices(&["claude","codex","antigravity","unknown"]),
        "background":background, "resumes_on":choices(&["tasks_end"]), "queue_held":flag(), "last_turn":choices(&["cancelled"])
    });
    if !matches!(view, Chat::InList) {
        status.push("closed");
        fields["closed_at"] = timestamp();
        rules.push(only_when("closed", "closed_at"));
    }
    status.push("unknown");
    fields["status"] = choices(&status);
    match view {
        Chat::InList | Chat::InWorkspace => {
            fields["waiting_on"] = nonempty(wait_summary());
            fields["pending_proposals"] =
                nonempty(object(&["proposal", "revision"], json!({"proposal":link("proposal"),"revision":positive()})));
        }
        Chat::Detail => {
            required.extend(["workspace", "started_by"]);
            fields["workspace"] = link("workspace");
            fields["started_by"] = starter();
            fields["waiting_on"] = nonempty(approval());
            fields["pending_proposals"] = nonempty(proposals::pending_schema());
            fields["queued"] = nonempty(queued());
            fields["follows"] = nonempty(follow());
            fields["failure"] = failure();
            rules.push(only_when("failed", "failure"));
        }
    }
    let mut schema = object(&required, fields);
    schema["allOf"] = Value::Array(rules);
    schema
}

fn only_when(status: &str, field: &str) -> Value {
    json!({
        "if":{"properties":{"status":{"const":status}},"required":["status"]},
        "then":{"required":[field]}, "else":{"not":{"required":[field]}}
    })
}

fn call() -> Value {
    choices(&["command", "change", "fetch", "tool", "other", "unknown"])
}

fn wait_summary() -> Value {
    let kinds = choices(&["questions", "plan", "network", "access", "server", "unknown"]);
    json!({"oneOf":[
        object(&["kind"], json!({"kind":kinds})),
        object(&["kind","call"], json!({"kind":choices(&["call"]),"call":call()}))
    ]})
}

fn approval() -> Value {
    let option = object(&["label"], json!({"label":text(),"description":text(),"recommended":flag(),"preview":text()}));
    let question = object(
        &["text", "choose", "typed"],
        json!({
            "text":text(), "context":text(), "header":text(), "choose":choices(&["one","several","unknown"]),
            "typed":choices(&["yes","no","secret","unknown"]), "options":nonempty(option)
        }),
    );
    json!({"oneOf":[
        object(&["kind","question_id","questions"], json!({
            "kind":choices(&["questions"]), "question_id":text(), "can_answer":flag(), "questions":nonempty(question)
        })),
        object(&["kind","requires_person","plan"], json!({
            "kind":choices(&["plan"]), "requires_person":flag(), "plan":text(), "file":text(), "omitted_chars":positive()
        })),
        object(&["kind","requires_person","call","what"], json!({
            "kind":choices(&["call"]), "requires_person":flag(), "call":call(),
            "what":{"type":"string","maxLength":MOST_CALL_CHARS}, "omitted_chars":positive()
        })),
        object(&["kind","requires_person","host"], json!({
            "kind":choices(&["network"]), "requires_person":flag(), "host":text()
        })),
        object(&["kind","requires_person"], json!({
            "kind":choices(&["access"]), "requires_person":flag(), "read":nonempty(text()),
            "write":nonempty(text()), "network":flag(), "unknown":flag()
        })),
        object(&["kind","requires_person","server","message"], json!({
            "kind":choices(&["server"]), "requires_person":flag(), "server":text(), "message":text()
        })),
        object(&["kind"], json!({"kind":choices(&["unknown"])}))
    ]})
}

fn queued() -> Value {
    let mut event = super::fields::news();
    event["properties"]["queued_prompt_id"] = text();
    crate::hub::tools::mcp::schema::require(&mut event, &["queued_prompt_id"]);
    json!({"oneOf":[
        event,
        object(&["queued_prompt_id","from","text"], json!({
            "queued_prompt_id":text(), "from":sender(), "text":text(), "question_id":text(), "files":nonempty(text()), "omitted_chars":positive()
        })),
        object(&["queued_prompt_id","from","kind"], json!({
            "queued_prompt_id":text(), "from":sender(), "kind":choices(&["compaction"])
        }))
    ]})
}

fn follow() -> Value {
    json!({"oneOf":[
        object(&["follow_id","kind","pull_requests","until"], json!({
            "follow_id":text(), "kind":choices(&["pull_requests"]),
            "pull_requests":nonempty(positive()), "until":until(), "deadline":timestamp()
        })),
        object(&["follow_id","kind","chat"], json!({"follow_id":text(), "kind":choices(&["chat"]), "chat":link("chat")})),
        object(&["follow_id","kind","workspace"], json!({
            "follow_id":text(), "kind":choices(&["start"]), "workspace":link("workspace")
        })),
        object(&["follow_id","kind"], json!({"follow_id":text(),"kind":choices(&["unknown"])}))
    ]})
}

pub(super) fn failure() -> Value {
    object(
        &["kind"],
        json!({
            "kind":choices(&["turn_error","request_failed","agent_exited","start_failed","agent_stopped",
                             "worker_lost","hub_restart","no_account","unknown"]),
            "message":{"type":"string","maxLength":MOST_FAILURE_CHARS}, "omitted_chars":positive(),
            "exit_code":{"type":"integer"}, "signal":{"type":"integer"},
            "resumes_on":choices(&["next_prompt"]), "prompt_dropped":flag()
        }),
    )
}

pub(super) fn background() -> Value {
    object(
        &[],
        json!({
            "command":positive(), "subagent":positive(), "monitor":positive(), "wait":positive(), "unknown":positive()
        }),
    )
}
