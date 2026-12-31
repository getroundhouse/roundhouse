use protocol::client::ErrorCode;
use protocol::link::Link;
use protocol::model::AskKey;
use protocol::worker::ToolFileKind;
use serde_json::{Map, Value, json};

use super::brief::{self, text};
use super::said::{refused, started};
use crate::hub::agents::StartModel;
use crate::hub::tools::mcp::{Called, Caller, call_of, key_of, schema};
use crate::hub::workspaces::StartWorkspace;

pub(in crate::hub::tools::mcp) const START: &str = "start_workspace";

const DESCRIPTION: &str = "Starts a workspace on this hub, with its own branch and a chat whose agent gets your \
    prompt once setup is done. Write the prompt for an agent that knows nothing of this chat. Roundhouse tells you in \
    this chat when the prompt is taken, or why it wasn't. Each call starts another workspace. Use stop_following with follow_id to \
    stop waiting.";

pub(in crate::hub::tools::mcp) fn definition() -> Value {
    let mut fields = brief::fields(
        "repository",
        &json!({"type":"string", "description":"Repository name from list_projects. Needed only when the selected project has more than one."}),
    );
    fields["initial_title"]["description"] = json!(
        "One short title for both the new workspace and its first chat. Omit to generate one from the prompt. Each can update independently."
    );
    fields["follow"]["description"] = json!(
        "Also follow the new chat before it receives the prompt. This call returns the startup follow_id. Startup news gives the separate chat_follow_id once the chat exists. Stopping one leaves the other alone."
    );
    fields["project"] = schema::link("project");
    fields["project"]["description"] =
        json!("Use a project link from list_projects. Defaults to this workspace’s project.");
    fields["base"] = json!({"type":"string", "description":"Omit to start from the repository's default branch. Otherwise give a branch or commit. Use origin/main for the remote branch or refs/heads/main for the local one."});
    fields["provider"] = json!({"type":"string", "description":"Where the workspace runs, such as local for the hub's own computer, if not the project's provider. An unknown name is refused with the ones the project can use."});
    let input = brief::input(fields);
    json!({
        "name": START,
        "title": "Start a workspace",
        "description": DESCRIPTION,
        "inputSchema": input,
        "outputSchema": crate::hub::tools::mcp::follows::workspace_schema(),
        // It adds a workspace and a chat to what the hub keeps, as proposing adds a proposal, and each call adds another.
        "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false },
    })
}

/// Keyed by the agent's call when its CLI names it, so a hub asked again starts one workspace. The files it names are
/// read from the caller's worktree as they are now.
pub(in crate::hub::tools::mcp) async fn start(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let (mut asked, model, paths) = match arguments(params, &caller.key) {
        Ok(read) => read,
        Err(why) => return refused("invalid_input", &why),
    };
    let chat = &caller.chat;
    if !paths.is_empty() {
        // A retry must still find the start after the agent has moved or removed the files.
        match caller.hub.previous_start(&chat.chat_id, &asked.key).await {
            Ok(Some(earlier)) => return started(&earlier),
            Ok(None) => {}
            Err(error) => return refused("refused", &error.message),
        }
        asked.attachments = match caller.files(ToolFileKind::Required, paths).await {
            Ok(files) => files.into_iter().map(|file| file.contents).collect(),
            Err(error) if error.code == ErrorCode::InvalidRequest => return refused("invalid_input", &error.message),
            Err(_) => return refused("refused", "the worker couldn't send the files"),
        };
    }
    match caller.hub.start_workspace(&chat.workspace_id, chat.chat_id.clone(), asked, model).await {
        Ok(answer) => started(&answer),
        Err(error) => refused("refused", &error.message),
    }
}

pub(super) fn arguments(
    params: &Map<String, Value>,
    fallback: &AskKey,
) -> Result<(StartWorkspace, StartModel, Vec<String>), String> {
    let (args, brief) = brief::read(params, &["project", "repository", "base", "provider"])?;
    let call = call_of(params);
    let asked = StartWorkspace {
        follow_chat: brief.follow,
        initial_title: brief.initial_title,
        prompt: brief.prompt,
        attachments: Vec::new(),
        project_id: match args.get("project") {
            None => None,
            Some(value) => match value.as_str().and_then(|text| text.parse().ok()) {
                Some(Link::Project(id)) => Some(id),
                _ => return Err("give a project link from list_projects".into()),
            },
        },
        repository: text(args, "repository")?,
        mode: brief.mode,
        base_ref: text(args, "base")?,
        provider: text(args, "provider")?,
        key: key_of(call.as_ref(), fallback),
        call,
    };
    Ok((asked, brief.model, brief.files))
}
