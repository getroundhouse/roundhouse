use protocol::worker::reads::MOST_TURNS;
use serde_json::{Value, json};

use super::fields::{chat_input, definition, described, news, sender};
use crate::hub::tools::mcp::schema::{choices, link, nonempty, object, positive, text, timestamp};

pub(in crate::hub::tools::mcp::reads) fn transcript() -> Value {
    let mut input = object(
        &[],
        json!({
            "chat":chat_input(),
            "turns":{"type":"integer","minimum":1,"maximum":MOST_TURNS,"default":1,
                     "description":format!("Read up to this many matching turns, from 1 to {MOST_TURNS}. Defaults to 1.")},
            "before":described(positive(), "Use the page's before to continue in the same view. To open a prompt's exchange, use its turn's get_transcript_before with view conversation and turns 2."),
            "view":{"type":"string","enum":["prompts","conversation","expanded","diagnostics","timeline"],"default":"conversation",
                    "description":"Use prompts for the person's prompts and responses to proposals, conversation for prompts, replies and progress in unfinished turns, or expanded to include progress in completed turns. For individual events in sequence order, use diagnostics for markers alone or timeline to include conversation text and saved chat title summaries. Filter by the titles category for title checks. Use limit instead of turns for both event views."}
        }),
    );
    super::diagnostics::add_filters(&mut input);
    let turn = object(
        &["end", "parts"],
        json!({
            "end":choices(&["success","cancelled","error","unknown","not_recorded","after_window"]),
            "parts":{"type":"array","items":part()}, "ended_at":timestamp(),
            "get_transcript_before":described(positive(), "Pass as before in conversation or expanded to read back from this turn.")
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
        "Reads a chat's newest matching turns or older ones with before. Use view prompts to review what the person \
         asked for. Use timeline with around and a sequence number to see the messages and events surrounding a failure. Excludes tool arguments and output.",
        input,
        json!({"type":"object","oneOf":[output,super::diagnostics::history(),super::diagnostics::blocks()]}),
    )
}

fn part() -> Value {
    let prompt = choices(&["prompt"]);
    let mut event = news();
    event["properties"]["kind"] = prompt.clone();
    event["properties"]["at"] = timestamp();
    crate::hub::tools::mcp::schema::require(&mut event, &["kind", "at"]);
    json!({"oneOf":[
        object(&["kind","at","from","text"], json!({
            "kind":prompt, "at":timestamp(), "from":sender(), "text":text(), "question_id":text(), "files":nonempty(text()), "omitted_chars":positive()
        })),
        object(&["kind","at","from","text","proposal","revision"], json!({
            "kind":prompt, "at":timestamp(), "from":sender(), "text":text(), "omitted_chars":positive(),
            "proposal":link("proposal"), "revision":positive()
        })),
        event,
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
