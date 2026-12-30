use serde_json::{Value, json};

use crate::hub::tools::mcp::pull_requests;
use crate::hub::tools::mcp::schema::{
    choices, failed_checks, link, nonempty, object, positive, text, timestamp, until,
};

pub(super) fn started() -> Value {
    let mut schema = pull_requests::schemas::snapshot();
    let fields = &mut schema["properties"];
    fields["change"] = choices(&["started", "unchanged", "updated", "ended"]);
    fields["requested"] = nonempty(positive());
    fields["until"] = until();
    fields["previous_until"] = until();
    fields["deadline"] = timestamp();
    fields["last_read_error"] = text();
    fields["last_attempt_at"] = timestamp();
    fields["merged"] = nonempty(positive());
    fields["affected"] = nonempty(positive());
    fields["existing_problems"] = nonempty(object(
        &["happened"],
        json!({
            "happened":text(),"pull_request":positive(),"check_revision":text(),
            "checks":failed_checks(),"until":until(),"reason":text()
        }),
    ));
    crate::hub::tools::mcp::schema::require(&mut schema, &["change", "requested", "until"]);
    receipt(schema)
}

pub(super) fn stopped() -> Value {
    let schema = object(
        &["already_ended"],
        json!({
            "already_ended":{"type":"boolean"}, "pull_requests":{"type":"array","items":positive()},
            "until":until(),"merged":nonempty(positive()),"workspace":link("workspace"),"chat":link("chat"),"affected":nonempty(positive())
        }),
    );
    receipt(schema)
}

pub(in crate::hub::tools::mcp) fn workspace() -> Value {
    receipt(object(&["workspace"], json!({"workspace":link("workspace")})))
}

pub(super) fn receipt(mut schema: Value) -> Value {
    crate::hub::tools::mcp::schema::require(&mut schema, &["follow_id", "follow_ended"]);
    let fields = &mut schema["properties"];
    fields["follow_id"] = text();
    fields["follow_ended"] = json!({"type":"boolean"});
    fields["end_reason"] = text();
    fields["ended_at"] = timestamp();
    schema["if"] = json!({"properties":{"follow_ended":{"const":true}}});
    schema["then"] = json!({"required":["end_reason","ended_at"]});
    schema
}
