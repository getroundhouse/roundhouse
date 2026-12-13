use protocol::model::{DiffComment, SessionId};
use protocol::worker::{DiffComments, ReadDiffComments};
use serde_json::{Value, json};

use super::super::mcp::Called;
use crate::asks::Asks;
use crate::tools::schema::{choices, object, positive, text};

pub(in super::super) const NAME: &str = "get_diff_comments";

const DESCRIPTION: &str = "Reads the review comments the person has left on lines of this workspace's diff in \
    Roundhouse, oldest first: each one's file and line, whether that line is one the diff removes, and what it says. \
    The diff is this workspace's changes against its base. A comment stays until the person deletes it, so one you've \
    already addressed can still be there. Use this when the person mentions their comments on the diff, or asks you to \
    address them.";

pub(in super::super) fn definition() -> Value {
    json!({
        "name": NAME,
        "outputSchema":object(&["comments"],json!({
            "comments":{"type":"array","items":object(&["path","line","side","text"],json!({
                "path":text(), "line":positive(), "side":choices(&["old","new","unknown"]), "text":text()
            }))}
        })),
        "title": "Get the diff's comments",
        "description": DESCRIPTION,
        "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
        "annotations": { "readOnlyHint": true, "openWorldHint": false },
    })
}

pub(in super::super) async fn call(asks: &Asks, session_id: &SessionId) -> Called {
    match asks.ask(session_id.clone(), ReadDiffComments).await {
        Ok(DiffComments { comments }) => Called::record(describe(&comments)),
        Err(e) => Called::error("read_failed", format!("Roundhouse couldn't read the diff's comments: {}", e.message)),
    }
}

pub(super) fn describe(comments: &[DiffComment]) -> Value {
    let rows: Vec<_> =
        comments.iter().map(|c| json!({"path":c.path,"line":c.line,"side":c.side,"text":c.text})).collect();
    json!({"comments":rows})
}
