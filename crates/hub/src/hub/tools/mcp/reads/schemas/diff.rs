use serde_json::{Value, json};

use super::fields::{definition, described, workspace_input};
use crate::hub::tools::mcp::schema::{choices, flag, link, nonempty, object, positive, text, timestamp};

pub(in crate::hub::tools::mcp::reads) fn diff() -> Value {
    let listed = object(
        &["base_commit", "path", "untracked"],
        json!({
            "base_commit":text(), "path":text(), "untracked":{"type":"boolean"}, "occurrence":positive()
        }),
    );
    let selected = object(&["base_commit", "paths_read"], json!({"base_commit":text(),"paths_read":positive()}));
    let after = json!({"type":"object","oneOf":[listed,selected]});
    let mut input = object(
        &["workspace"],
        json!({
            "workspace":workspace_input(),
            "paths":{"type":"array","items":{"type":"string","minLength":1},
                     "description":"Only these files, in this order. Use paths from the change list."},
            "after":described(after.clone(),
                "Pass back the previous answer's after value with the same workspace and paths to read the next files.")
        }),
    );
    input["allOf"] = json!([{
        "if":{"required":["paths"],"properties":{"paths":{"minItems":1}}},
        "then":{"properties":{"after":selected}}, "else":{"properties":{"after":listed}}
    }]);

    let count = json!({"type":"integer","minimum":0});
    let mut output = object(
        &["workspace", "base"],
        json!({
            "workspace":link("workspace"), "base":text(), "observed_at":timestamp(),
            "total_files":count, "added":count, "removed":count, "files":{"type":"array","items":file()},
            "after":after, "remaining":positive(), "next":object(&["paths"], json!({"paths":nonempty(text())})),
            "cached":flag(), "machine":choices(&["starting","not_connected","unknown"]),
            "message":text(), "summary":choices(&["unavailable"])
        }),
    );
    let omitted =
        ["files", "total_files", "added", "removed", "remaining", "after", "next"].map(|key| json!({"required":[key]}));
    let continued = json!({"required":["after"],"properties":{"after":listed}});
    output["allOf"] = json!([
        {"if":{"properties":{"summary":{"const":"unavailable"}},"required":["summary"]},
         "then":{"not":{"anyOf":omitted}}, "else":{"required":["total_files","files","added","removed","observed_at"]}},
        {"if":{"properties":{"cached":{"const":true}},"required":["cached"]},"then":{"required":["observed_at","machine"]}},
        {"if":{"required":["after"]},"then":{"properties":{"files":{"minItems":1}}}},
        {"if":{"required":["remaining"]},"then":continued},
        {"if":continued,"then":{"required":["remaining"]}}
    ]);
    definition(
        "get_workspace_diff",
        "Get workspace diff",
        "Reads a workspace's changes against its base, including uncommitted changes. May wake its machine. \
         Use after for more files and paths for patches.",
        input,
        output,
    )
}

fn file() -> Value {
    let count = json!({"type":"integer","minimum":0});
    let mut schema = object(
        &["path", "change"],
        json!({
            "path":text(), "change":choices(&["added","modified","deleted","renamed","type_changed","untracked","unchanged","unknown"]),
            "from":text(), "added":count, "removed":count, "patch":text(), "omitted_lines":positive(),
            "patch_omitted":choices(&["binary","invalid_path_encoding","too_large","out_of_time","unknown"])
        }),
    );
    schema["allOf"] = json!([
        {"if":{"properties":{"change":{"const":"renamed"}},"required":["change"]},"then":{"required":["from"]}},
        {"not":{"required":["patch","patch_omitted"]}}
    ]);
    schema["dependentRequired"] = json!({"omitted_lines":["patch"]});
    schema
}
