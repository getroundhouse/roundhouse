use protocol::worker::reads::MOST_LISTED;
use serde_json::{Value, json};

use super::chats::{Chat, chat_schema};
use super::fields::{definition, described, setup, starter, workspace_input};
use crate::tools::schema::{choices, link, nonempty, object, positive, text, timestamp};

pub(in crate::tools::reads) fn list() -> Value {
    let input = object(
        &[],
        json!({
            "status":{
                "type":"array", "items":choices(&["working","waiting","idle","failed","setting_up"]),
                "description":"Match any of working, waiting, idle, failed or setting_up. Waiting includes open approvals and unanswered proposals."
            },
            "started_by_me":{"type":"boolean","description":"Only workspaces this chat started."},
            "archived":{"type":"boolean","description":"Include archived workspaces."},
            "before":described(link("workspace"), "Use the workspace link returned in before to read older matches.")
        }),
    );
    let mut output = object(
        &["total", "matched", "workspaces"],
        json!({
            "total":count(), "matched":count(), "remaining":positive(), "before":link("workspace"),
            "workspaces":{"type":"array","items":workspace_schema(false),"maxItems":MOST_LISTED}
        }),
    );
    output["dependentRequired"] = json!({"before":["remaining"],"remaining":["before"]});
    output["if"] = json!({"required":["before"]});
    output["then"] = json!({"properties":{"workspaces":{"minItems":1}}});
    definition(
        "list_workspaces",
        "List workspaces",
        "Lists this project's workspaces newest first, with their pull requests and open chats. Each match includes \
         all its open chats. Repeat the filters with before for the next page.",
        input,
        output,
    )
}

pub(in crate::tools::reads) fn workspace() -> Value {
    definition(
        "get_workspace",
        "Get workspace",
        "Reads a workspace in this project, including its closed chats.",
        object(&["workspace"], json!({"workspace":workspace_input()})),
        workspace_schema(true),
    )
}

fn workspace_schema(detail: bool) -> Value {
    let mut required = vec!["workspace", "name", "branch", "started_by", "pull_request"];
    if detail {
        required.push("chats");
    }
    let chats = if detail { Chat::InWorkspace } else { Chat::InList };
    let mut schema = object(
        &required,
        json!({
            "workspace":link("workspace"), "name":text(), "title":text(), "branch":text(), "started_by":starter(),
            "base":text(), "repository":text(),
            "state":choices(&["creating","archiving","restoring","archived","unknown"]),
            "archived_at":timestamp(), "setup":setup(), "pull_request":pull_request(),
            "chats":{"type":"array","items":chat_schema(chats)}, "followed_by_you":nonempty(link("follow"))
        }),
    );
    if !detail {
        schema["if"] = json!({"properties":{"state":{"const":"archived"}},"required":["state"]});
        schema["then"] = json!({"not":{"required":["chats"]}});
        schema["else"] = json!({"required":["chats"]});
    }
    schema
}

fn count() -> Value {
    json!({"type":"integer","minimum":0})
}

fn pull_request() -> Value {
    let checks = object(
        &[],
        json!({
            "revision":text(), "requirements_known":{"type":"boolean"}, "observed_at":timestamp(),
            "passed":count(), "pending":count(), "failed":nonempty(text()), "unknown":count()
        }),
    );
    let known = object(
        &["number", "state", "draft", "queued"],
        json!({
            "number":positive(), "state":choices(&["open","closed","merged","unknown"]),
            "draft":{"type":"boolean"}, "queued":{"type":"boolean"},
            "merge_state":choices(&["behind","blocked","clean","dirty","draft","has_hooks","unstable","computing","unknown"]),
            "review":choices(&["approved","changes_requested","required","not_required","unknown"]),
            "checks":checks, "observed_at":timestamp()
        }),
    );
    let unknown = object(&["state"], json!({"state":choices(&["unknown"])}));
    json!({"oneOf":[{"type":"null"},unknown,known]})
}
