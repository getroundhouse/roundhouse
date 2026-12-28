use protocol::model::{MAX_OPTIONS, MAX_QUESTIONS, MIN_OPTIONS};
use serde_json::{Value, json};

use crate::hub::tools::mcp::schema::{choices, flag, link, object, positive, text};

pub(super) fn receipt() -> Value {
    object(
        &["proposal", "revision", "title"],
        json!({
            "proposal":link("proposal"), "revision":positive(), "title":text(), "previous_response":previous(),
            "message":text(), "withdrawn":flag()
        }),
    )
}

pub(super) fn detail() -> Value {
    let mut schema = proposal();
    let fields = &mut schema["properties"];
    fields["newest_revision"] = positive();
    fields["status"] =
        choices(&["waiting", "superseded", "responded", "another_round", "withdrawn", "answered", "replied"]);
    fields["note"] = text();
    fields["why"] = text();
    fields["answers"] = answers();
    fields["undelivered_reply"] = previous();
    fields["replied_by"] = link("chat");
    schema["required"] = json!(["proposal", "revision", "newest_revision", "title", "context", "questions", "status"]);
    schema
}

pub(in crate::hub::tools::mcp) fn pending_schema() -> Value {
    let short = object(
        &["proposal", "revision", "title", "details_omitted"],
        json!({
            "proposal":link("proposal"), "revision":positive(), "title":text(), "details_omitted":flag()
        }),
    );
    json!({"oneOf":[short,proposal()]})
}

fn answers() -> Value {
    let choice = object(
        &["question", "header", "letter", "label"],
        json!({"question":positive(),"header":text(),"letter":letter(),"label":text()}),
    );
    let written = object(&["question", "header", "text"], json!({"question":positive(),"header":text(),"text":text()}));
    json!({"type":"array","items":{"oneOf":[choice,written]}})
}

fn previous() -> Value {
    object(
        &["revision", "kind"],
        json!({
            "revision":positive(), "kind":choices(&["answered","replied","another_round","unknown"]),
            "note":text(), "answers":answers(), "replied_by":link("chat")
        }),
    )
}

pub(super) fn letter() -> Value {
    json!({"type":"string","pattern":"^[A-Z]$"})
}

fn proposal() -> Value {
    let option = object(
        &["letter", "label", "description", "body"],
        json!({
            "letter":letter(), "label":text(), "description":text(), "body":text()
        }),
    );
    let question = object(
        &["number", "header", "question", "options"],
        json!({
            "number":positive(), "header":text(), "question":text(), "details":text(),
            "options":{"type":"array","items":option,"minItems":MIN_OPTIONS,"maxItems":MAX_OPTIONS},
            "recommended":letter(), "why":text()
        }),
    );
    object(
        &["proposal", "revision", "title", "context", "questions"],
        json!({
            "proposal":link("proposal"), "revision":positive(), "title":text(), "context":text(), "changed":text(),
            "questions":{"type":"array","items":question,"minItems":1,"maxItems":MAX_QUESTIONS},
            "previous_response":previous()
        }),
    )
}
