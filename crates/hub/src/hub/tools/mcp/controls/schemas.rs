use std::sync::LazyLock;

use protocol::model::Title;
use serde_json::{Value, json};

use super::super::schema::{choices, flag, link, object, text};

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

static CONTROLS: LazyLock<Vec<Control>> = LazyLock::new(|| {
    let chat = object(&["chat"], json!({"chat":link("chat")}));
    let workspace = object(&["workspace"], json!({"workspace":link("workspace")}));
    let title = json!({
        "type":"string", "minLength":1, "maxLength":Title::MOST_TYPED_CHARS,
        "description":"Only rename when the person asks. A rename stops automatic title updates. Use initial_title at startup to allow updates."
    });
    let rename = object(&["workspace", "title"], json!({"workspace":link("workspace"), "title":title}));
    let mut change = object(
        &["chat"],
        json!({
            "chat":link("chat"), "title":title, "model":text(), "effort":text(), "mode":choices(&["full_access","plan"])
        }),
    );
    change["minProperties"] = json!(2);
    let nothing = object(&[], json!({}));
    let after_turn = object(&["workspace", "after_turn"], json!({"workspace":link("workspace"), "after_turn":text()}));
    let force = |agreed| json!({"type":"boolean","default":false,"description":format!("Only if the person has explicitly agreed to {agreed}.")});
    let archive = object(&["workspace"], json!({"workspace":link("workspace"), "force":force("lose that work")}));
    let close = object(&["chat"], json!({"chat":link("chat"), "force":force("interrupt that chat")}));
    let mut all = vec![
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
            "Stop all work in another chat on this hub, including its background work and follows, and hold its queue. Queued prompts stay.",
            &chat,
            &chat,
            true,
        ),
        control(
            "close_chat",
            "Close a chat",
            "Close another chat on this hub and clear its draft. Its agent stops soon after. Chats with history can be reopened. An unused chat is deleted. If that could interrupt work, it answers needs_force and changes nothing.",
            &close,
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
            "Archive another workspace on this hub now, keeping its branch and chats. Only use force if the person \
             explicitly agreed to lose that work. For your own workspace, use archive_self_after_turn.",
            &archive,
            &workspace,
            true,
        ),
        control(
            "archive_self_after_turn",
            "Archive this workspace after this turn",
            "Archive this workspace when your turn succeeds, keeping its branch and chats. Call once you're done, after \
             confirming any requested merge. New prompts leave the request in place. Use cancel_self_archive if plans \
             change. Pending work at the end of the turn prevents archiving.",
            &nothing,
            &after_turn,
            true,
        ),
        control(
            "cancel_self_archive",
            "Keep this workspace",
            "Cancel this chat's request to archive this workspace after the turn.",
            &nothing,
            &workspace,
            false,
        ),
        control(
            "restore_workspace",
            "Restore a workspace",
            "Restore another archived workspace on this hub and start setup again.",
            &workspace,
            &workspace,
            false,
        ),
    ];
    all.extend(section_controls());
    all
});

fn section_controls() -> [Control; 5] {
    let name = json!({"type":"string","minLength":1,"maxLength":Title::MOST_TYPED_CHARS});
    let icon = choices(&["route", "list_checks", "star", "flag", "bookmark"]);
    let id = object(&["section_id"], json!({"section_id":text()}));
    let applied = object(&["applied"], json!({"applied":flag()}));
    [
        control(
            "create_workspace_section",
            "Create a workspace section",
            "Add a named sidebar section on this hub. Use move_workspace_to_section with its section_id to group workspaces from any project.",
            &object(&["name"], json!({"name":name,"icon":icon})),
            &id,
            false,
        ),
        control(
            "rename_workspace_section",
            "Rename a workspace section",
            "Set the name and icon of a section from list_workspace_sections. Omit icon to remove it.",
            &object(&["section_id", "name"], json!({"section_id":text(),"name":name,"icon":icon})),
            &applied,
            false,
        ),
        control(
            "remove_workspace_section",
            "Remove a workspace section",
            "Remove a section from list_workspace_sections. Its workspaces return to Unsorted and keep their projects and pins.",
            &id,
            &applied,
            true,
        ),
        control(
            "reorder_workspace_section",
            "Reorder workspace sections",
            "Move a section just before another section by ID. Omit before to put it last.",
            &object(&["section_id"], json!({"section_id":text(),"before":text()})),
            &applied,
            false,
        ),
        control(
            "move_workspace_to_section",
            "Move a workspace to a section",
            "Move a workspace on this hub to a section from list_workspace_sections. Omit section_id to return it to Unsorted. Its project stays the same.",
            &object(&["workspace"], json!({"workspace":link("workspace"),"section_id":text()})),
            &applied,
            false,
        ),
    ]
}
