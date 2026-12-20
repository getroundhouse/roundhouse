use std::sync::LazyLock;

use protocol::model::Title;
use serde_json::{Value, json};

use super::super::schema::{choices, link, object, text};

#[derive(Debug, PartialEq, Eq)]
pub(in crate::hub::tools::mcp) struct Control {
    pub(super) name: &'static str,
    definition: Value,
}

impl Control {
    pub(in crate::hub::tools::mcp) fn named(name: &str) -> Option<&'static Self> {
        CONTROLS.iter().find(|control| control.name == name)
    }
}

pub(in crate::hub::tools::mcp) fn definitions() -> impl Iterator<Item = Value> {
    CONTROLS.iter().map(|control| control.definition.clone())
}

fn control(
    name: &'static str,
    title: &str,
    description: &str,
    input: &Value,
    receipt: &Value,
    destructive: bool,
) -> Control {
    let definition = json!({
        "name": name, "title": title, "description": description,
        "inputSchema":input, "outputSchema":receipt,
        "annotations":{"readOnlyHint":false,"destructiveHint":destructive,"idempotentHint":false,"openWorldHint":false}
    });
    Control { name, definition }
}

static CONTROLS: LazyLock<[Control; 7]> = LazyLock::new(|| {
    let chat = object(&["chat"], json!({"chat":link("chat")}));
    let workspace = object(&["workspace"], json!({"workspace":link("workspace")}));
    let title = json!({"type":"string","minLength":1,"maxLength":Title::MOST_TYPED_CHARS});
    let rename = object(&["workspace", "title"], json!({"workspace":link("workspace"), "title":title}));
    let mut change = object(
        &["chat"],
        json!({
            "chat":link("chat"), "title":title, "model":text(), "effort":text(), "mode":choices(&["full_access","plan"])
        }),
    );
    change["minProperties"] = json!(2);
    let mut archived = workspace.clone();
    archived["properties"]["after_turn"] = text();
    let archive = object(
        &["workspace"],
        json!({
            "workspace":link("workspace"),
            "force":{"type":"boolean","default":false,"description":"Only if the person has explicitly agreed to lose that work."}
        }),
    );
    [
        control(
            "change_workspace",
            "Rename a workspace",
            "Change the title of another workspace on this hub. Its directory and branch stay the same.",
            &rename,
            &workspace,
            false,
        ),
        control(
            "change_chat",
            "Change a chat",
            "Change the title, model, effort or mode of another open chat on this hub. Give at least one. Choose a model and effort the agent offers.",
            &change,
            &chat,
            false,
        ),
        control(
            "stop_chat",
            "Stop a chat",
            "Stop the current turn in another chat on this hub and hold its queue. This can also cancel workspace setup.",
            &chat,
            &chat,
            true,
        ),
        control(
            "close_chat",
            "Close a chat",
            "Close another chat on this hub. This stops its agent and clears its draft. Chats with history can be reopened. An unused chat is deleted.",
            &chat,
            &chat,
            true,
        ),
        control(
            "reopen_chat",
            "Reopen a chat",
            "Reopen a closed chat on this hub without starting a turn.",
            &chat,
            &chat,
            false,
        ),
        control(
            "archive_workspace",
            "Archive a workspace",
            "Archive a workspace on this hub, keeping its branch and chats. Get this workspace's link from get_workspace \
             with no arguments. If asked to archive this workspace, call once you're done, after confirming any requested \
             merge. It archives when your turn succeeds. A new prompt cancels the request and pending work prevents it. \
             Other workspaces archive immediately. Only use force for another workspace if the person explicitly agreed \
             to lose that work.",
            &archive,
            &archived,
            true,
        ),
        control(
            "restore_workspace",
            "Restore a workspace",
            "Restore another archived workspace on this hub and start setup again.",
            &workspace,
            &workspace,
            false,
        ),
    ]
});
