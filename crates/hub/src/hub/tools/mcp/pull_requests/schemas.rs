use serde_json::{Value, json};

use crate::hub::tools::mcp::schema::{choices, object, positive, text, timestamp};

pub(in crate::hub::tools::mcp) fn snapshot() -> Value {
    object(
        &["repository", "observed_at", "pull_requests"],
        json!({
            "repository":text(),"observed_at":timestamp(),"pull_requests":{"type":"array","items":record()}
        }),
    )
}

pub(in crate::hub::tools::mcp) fn record() -> Value {
    let stack = object(
        &["destination", "dependencies", "linear"],
        json!({
            "destination":text(),"dependencies":{"type":"array","items":positive()},"linear":{"type":["boolean","null"]}
        }),
    );
    let check = object(
        &["name", "source", "state"],
        json!({
            "name":text(),"source":text(),"state":choices(&["passed","pending","failed","unknown"]),
            "failure":choices(&["failure","timed_out","cancelled","action_required","stale","startup_failure",
                "status_failure","status_error","unknown"]),
            "required":{"type":"boolean"},"url":text()
        }),
    );
    let checks = object(
        &["observed_at", "revision", "requirements_known", "items"],
        json!({
            "revision":{"type":["string","null"]}, "observed_at":timestamp(), "requirements_known":{"type":"boolean"},
            "items":{"type":"array","items":check}
        }),
    );
    let mut schema = summary(checks);
    let properties = &mut schema["properties"];
    properties["title"] = text();
    properties["url"] = text();
    properties["head"] = text();
    properties["base"] = text();
    properties["base_branch"] = text();
    properties["mergeable"] = choices(&["mergeable", "conflicting", "unknown"]);
    properties["queue"] = choices(&["awaiting_checks", "locked", "mergeable", "queued", "unmergeable", "unknown"]);
    properties["stack"] = stack;
    crate::hub::tools::mcp::schema::require(
        &mut schema,
        &["title", "url", "head", "base", "base_branch", "mergeable", "merge_state", "review", "observed_at"],
    );
    schema
}

pub(in crate::hub::tools::mcp) fn summary(checks: Value) -> Value {
    let mut schema = object(
        &["number", "state", "draft", "queued"],
        json!({
            "number":positive(),"state":choices(&["open","closed","merged","unknown"]),
            "draft":{"type":"boolean"}, "queued":{"type":"boolean"},
            "merge_state":choices(&["behind","blocked","clean","dirty","draft","has_hooks","unstable","computing","unknown"]),
            "review":choices(&["approved","changes_requested","required","not_required","unknown"]),
            "observed_at":timestamp()
        }),
    );
    schema["properties"]["checks"] = checks;
    schema
}
