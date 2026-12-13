use protocol::worker::reads::MOST_TURNS;
use serde_json::{Value, json};

use super::fields::{chat_input, definition, described, sender, setup, until};
use crate::tools::schema::{choices, link, nonempty, object, positive, text, timestamp};

pub(in crate::tools::reads) fn transcript() -> Value {
    let input = object(
        &[],
        json!({
            "chat":chat_input(),
            "turns":{"type":"integer","minimum":1,"maximum":MOST_TURNS,"default":1,
                     "description":format!("How many turns to read back, from 1 to {MOST_TURNS}. Defaults to 1.")},
            "before":described(positive(), "The number the previous page returned for reading further back."),
            "passages":{"type":"boolean","description":"Include what the agent wrote between tool calls in ended turns too."}
        }),
    );
    let turn = object(
        &["end", "parts"],
        json!({
            "end":choices(&["success","cancelled","error","unknown","not_recorded","after_window"]),
            "parts":{"type":"array","items":part()}, "ended_at":timestamp()
        }),
    );
    let mut output = object(
        &["chat", "turns"],
        json!({
            "chat":link("chat"), "title":text(), "turns":{"type":"array","items":turn,"maxItems":MOST_TURNS}, "before":positive()
        }),
    );
    output["if"] = json!({"required":["before"]});
    output["then"] = json!({"properties":{"turns":{"minItems":1}}});
    definition(
        "get_transcript",
        "Get transcript",
        "Reads a chat's newest turns or older turns with before. Includes prompts and replies, plus passages so far \
         in an unfinished turn. Excludes tool calls and their output.",
        input,
        output,
    )
}

fn part() -> Value {
    let prompt = choices(&["prompt"]);
    json!({"oneOf":[
        object(&["kind","at","from","text"], json!({
            "kind":prompt, "at":timestamp(), "from":sender(), "text":text(), "files":nonempty(text()), "omitted_chars":positive()
        })),
        object(&["kind","at","from","text","proposal","revision"], json!({
            "kind":prompt, "at":timestamp(), "from":choices(&["roundhouse"]), "text":text(), "omitted_chars":positive(),
            "proposal":link("proposal"), "revision":positive()
        })),
        news(),
        object(&["kind","at","reason"], json!({
            "kind":choices(&["own_turn"]), "at":timestamp(),
            "reason":choices(&["task_ended","scheduled","goal","subagent_message","after_compaction","server_failed","unknown"]),
            "tasks":{"type":"array","items":choices(&["command","subagent","monitor","wait","unknown"])}
        })),
        object(&["kind","at","text"], json!({
            "kind":choices(&["passage","reply","turn_error","request_failed"]),
            "at":timestamp(), "text":text(), "omitted_chars":positive()
        }))
    ]})
}

fn news() -> Value {
    let happened = choices(&[
        "checks_failed",
        "conflicts",
        "changes_requested",
        "left_queue",
        "draft",
        "needs_rebase",
        "stack_changed",
        "unavailable",
        "reached",
        "closed",
        "gone",
        "timed_out",
        "stopped_by_person",
        "prompt_taken",
        "prompt_dropped",
        "settings_refused",
        "chat_not_started",
        "not_made",
        "cut_off",
        "unknown",
    ]);
    let mut schema = object(
        &["kind", "at", "from", "follow", "happened", "ended"],
        json!({
            "kind":choices(&["prompt"]), "at":timestamp(), "from":choices(&["roundhouse"]),
            "follow":link("follow"), "happened":happened, "ended":{"type":"boolean"},
            "pull_request":positive(), "pull_requests":{"type":"array","items":positive()},
            "checks":{"type":"array","items":text()}, "until":until(), "workspace":link("workspace"), "chat":link("chat"),
            "name":text(), "setup":setup(), "reason":text(), "why":text()
        }),
    );
    schema["allOf"] = json!([
        {"if":{"properties":{"happened":{"const":"checks_failed"}},"required":["happened"]},
         "then":{"required":["pull_request","checks"]}},
        {"if":{"properties":{"happened":{"const":"reached"}},"required":["happened"]},
         "then":{"required":["until","pull_requests"]}}
    ]);
    schema
}
