use protocol::model::DiffComment;
use serde_json::{Value, json};

use super::super::{Called, Caller};
use crate::hub::tools::mcp::schema::{choices, object, positive, text};

pub(in super::super) const NAME: &str = "get_diff_comments";

const DESCRIPTION: &str = "Reads the review comments the person has left on lines of this workspace's diff in \
    Roundhouse, oldest first: each one's file, last line, side and text. A range gives inclusive first and last \
    lines on the old or new side, or both. The context flag means it includes unchanged lines. \
    The diff is this workspace's changes against its base. A comment stays until the person deletes it, so one you've \
    already addressed can still be there. Use this when the person mentions their comments on the diff, or asks you to \
    address them.";

pub(in super::super) fn definition() -> Value {
    let span = object(&["first", "last"], json!({"first":positive(),"last":positive()}));
    json!({
        "name": NAME,
        "outputSchema":object(&["comments"],json!({
            "comments":{"type":"array","items":object(&["path","line","side","text"],json!({
                "path":text(), "line":positive(), "side":choices(&["old","new","unknown"]), "text":text(),
                "range":object(&[],json!({"old":span,"new":span,"context":{"type":"boolean"}}))
            }))}
        })),
        "title": "Get the diff's comments",
        "description": DESCRIPTION,
        "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
        "annotations": { "readOnlyHint": true, "openWorldHint": false },
    })
}

pub(in super::super) async fn call(caller: &Caller<'_>) -> Called {
    match caller.hub.comment_list(caller.session.workspace_id.clone()).await {
        Ok(comments) => Called::record(describe(&comments)),
        Err(e) => Called::error("read_failed", format!("Roundhouse couldn't read the diff's comments: {}", e.message)),
    }
}

pub(super) fn describe(comments: &[DiffComment]) -> Value {
    let rows: Vec<_> = comments
        .iter()
        .map(|c| {
            let mut row = json!({"path":c.path,"line":c.line,"side":c.side,"text":c.text});
            if let Some(range) = c.range {
                row["range"] = json!(range);
            }
            row
        })
        .collect();
    json!({"comments":rows})
}
