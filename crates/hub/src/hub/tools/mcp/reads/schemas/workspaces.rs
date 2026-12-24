use protocol::worker::reads::MOST_LISTED;
use serde_json::{Value, json};

use super::chats::{Chat, chat_schema};
use super::fields::{definition, described, project_filter, setup, starter};
use crate::hub::tools::mcp::schema::{choices, link, nonempty, object, positive, text, timestamp};

pub(in crate::hub::tools::mcp::reads) fn projects() -> Value {
    let project = object(
        &["project", "name", "current", "repositories"],
        json!({"project":link("project"), "name":text(), "current":{"type":"boolean"}, "repositories":{"type":"array","items":text()}}),
    );
    definition(
        "list_projects",
        "List projects",
        "Lists projects and their repository names on this hub, including projects without workspaces. The current flag marks this \
         workspace's project. Pass the project link to other tools.",
        object(&[], json!({"after":described(link("project"),"Pass after from the previous page to continue.")})),
        object(&["projects"], json!({"projects":{"type":"array","items":project},"after":link("project")})),
    )
}

pub(in crate::hub::tools::mcp::reads) fn sections() -> Value {
    let section = object(
        &["section_id", "name", "workspaces"],
        json!({"section_id":text(), "name":text(), "icon":text(), "workspaces":{"type":"array","items":link("workspace")}}),
    );
    definition(
        "list_workspace_sections",
        "List workspace sections",
        "List named sidebar sections in order across this hub, including empty sections and archived members. \
         Large sections continue under the same section_id. Pass after from the previous page to continue.",
        object(&[], json!({"after":positive()})),
        object(&["sections"], json!({"sections":{"type":"array","items":section},"after":positive()})),
    )
}

pub(in crate::hub::tools::mcp::reads) fn list() -> Value {
    let input = object(
        &[],
        json!({
            "project":project_filter(),
            "status":{
                "type":"array", "items":choices(&["working","waiting","idle","failed","setting_up"]),
                "description":"Match any of working, waiting, idle, failed or setting_up. Waiting includes open approvals and unanswered proposals."
            },
            "started_by_me":{"type":"boolean","description":"Only workspaces this chat started."},
            "archived":{"type":"boolean","description":"Include archived workspaces."},
            "chats":{
                "type":"string","enum":["open","all"],"default":"open",
                "description":"Choose which chats to return for each match. Only open chats count for status filters."
            },
            "before":described(link("workspace"), "Use the workspace link returned in before to read older matches.")
        }),
    );
    let mut output = object(
        &["total", "matched", "workspaces"],
        json!({
            "total":count(), "matched":count(), "remaining":positive(), "before":link("workspace"),
            "workspaces":{"type":"array","items":workspace_schema(),"maxItems":MOST_LISTED}
        }),
    );
    output["dependentRequired"] = json!({"before":["remaining"],"remaining":["before"]});
    output["if"] = json!({"required":["before"]});
    output["then"] = json!({"properties":{"workspaces":{"minItems":1}}});
    definition(
        "list_workspaces",
        "List workspaces",
        "Lists workspaces across projects on this hub, newest first, with pull requests and open chats. \
         Set chats to \"all\" to list closed chats after open ones. Use get_workspace for all chats in one workspace, \
         even an archived one. Repeat the filters with before for the next page.",
        input,
        output,
    )
}

pub(in crate::hub::tools::mcp::reads) fn workspace() -> Value {
    definition(
        "get_workspace",
        "Get workspace",
        "Reads a workspace on this hub, including its closed chats.",
        object(
            &[],
            json!({"workspace":described(link("workspace"), "The workspace's link. Leave out for this workspace.")}),
        ),
        workspace_schema(),
    )
}

fn workspace_schema() -> Value {
    object(
        &["workspace", "name", "branch", "started_by", "pull_request", "chats"],
        json!({
            "workspace":link("workspace"), "name":text(), "title":text(), "branch":text(), "started_by":starter(),
            "base":text(), "project":link("project"), "project_name":text(), "repository":text(),
            "state":choices(&["creating","archiving","restoring","archived","unknown"]),
            "archived_at":timestamp(), "setup":setup(), "pull_request":pull_request(),
            "chats":{"type":"array","items":chat_schema(Chat::Summary)}, "followed_by_you":nonempty(text())
        }),
    )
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
    let known = crate::hub::tools::mcp::pull_requests::schemas::summary(checks);
    let unknown = object(&["state"], json!({"state":choices(&["unknown"])}));
    json!({"oneOf":[{"type":"null"},unknown,known]})
}
