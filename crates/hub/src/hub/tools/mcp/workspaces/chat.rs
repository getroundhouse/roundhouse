//! A direct start saves the chat and its first prompt together. The next hub can deliver it if this one stops.
use protocol::client::{ApiError, ErrorCode};
use protocol::link::Link;
use protocol::model::{SessionId, TitleSource, ToolUseId, WorkspaceId};
use protocol::prompt::Prompt;
use protocol::worker::ToolFileKind;
use serde_json::{Map, Value, json};

use super::brief::{self, Brief};
use crate::error::internal;
use crate::hub::ready::ReadyWorkspace;
use crate::hub::tools::mcp::{Called, Caller, call_of, schema};
use crate::store::operations::{Operation, Saved};

pub(in crate::hub::tools::mcp) const NAME: &str = "start_chat";

const DESCRIPTION: &str = "Starts a chat in an existing workspace on this hub. Chats in a workspace share its \
    files and branch. Write a self-contained prompt. The answer confirms the hub saved it. Set follow to true \
    to hear about the new chat.";

pub(in crate::hub::tools::mcp) fn definition() -> Value {
    let mut workspace = schema::link("workspace");
    workspace["description"] = json!("The workspace's link. Leave out for this workspace.");
    let fields = brief::fields("workspace", &workspace);
    let output = json!({
        "chat": schema::link("chat"),
        "following": { "type": "boolean" },
        "follow_id": schema::text(),
    });
    json!({
        "name": NAME,
        "title": "Start a chat",
        "description": DESCRIPTION,
        "inputSchema": brief::input(fields),
        "outputSchema": schema::object(&["chat", "following"], output),
        "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false },
    })
}

fn arguments(params: &Map<String, Value>, home: &WorkspaceId) -> Result<(WorkspaceId, Brief), String> {
    let (args, brief) = brief::read(params, &["workspace"])?;
    let workspace = match args.get("workspace") {
        None => home.clone(),
        Some(value) => match value.as_str().and_then(|text| text.parse().ok()) {
            Some(Link::Workspace(id)) => id,
            _ => return Err("give a workspace link from list_workspaces".into()),
        },
    };
    Ok((workspace, brief))
}

pub(in crate::hub::tools::mcp) async fn start(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let (workspace, brief) = match arguments(params, &caller.session.workspace_id) {
        Ok(input) => input,
        Err(why) => return Called::error("invalid_input", why),
    };
    match start_once(caller, workspace, brief, call_of(params)).await {
        Ok((chat, follow)) => {
            let mut record = json!({"chat": Link::Session(chat).to_string(), "following":follow.is_some()});
            if let Some(id) = follow {
                caller.hub.announce_follows(&caller.session.id).await;
                record["follow_id"] = json!(id);
            }
            Called::record(record)
        }
        Err(error) if error.code == ErrorCode::InvalidRequest => Called::error("invalid_input", error.message),
        Err(error) => Called::error("refused", error.message),
    }
}

async fn start_once(
    caller: &Caller<'_>,
    workspace: WorkspaceId,
    brief: Brief,
    call: Option<ToolUseId>,
) -> Result<(SessionId, Option<protocol::model::FollowId>), ApiError> {
    let args = (workspace, brief, call.clone());
    let saved = caller
        .write_chat(NAME, call.as_ref(), args, async |(workspace, brief, call), operation| {
            let (id, saved) = create(caller, workspace, brief, call, operation).await?;
            // The chat and its prompt are saved. If its task can't open now, the prompt goes when it next does.
            if let Err(e) = caller.hub.scheduled_session(&id).await {
                tracing::warn!(name: "mcp.start_chat.unopened", session_id = %id, error = %e, "Couldn't open a new chat");
            }
            Ok(saved)
        })
        .await?;
    if let Saved::FollowedChat(id, follow) = saved {
        return Ok((id, Some(follow)));
    }
    let Saved::Session(id) = saved else { return Err(internal("wrong receipt for a chat start")) };
    Ok((id, None))
}

async fn create(
    caller: &Caller<'_>,
    workspace: WorkspaceId,
    brief: Brief,
    call: Option<ToolUseId>,
    operation: Operation,
) -> Result<(SessionId, Saved), ApiError> {
    let hub = caller.hub;
    let target = hub.target_workspace(&workspace).await?;
    ReadyWorkspace::new(target)?;
    let context = crate::hub::ModelContext::Workspace(workspace.clone());
    let chosen = hub.select_start(context, brief.model, brief.mode).await?;
    let mut chat = hub.fresh_session(workspace, chosen.agent, chosen.settings)?;
    if let Some(title) = brief.initial_title {
        chat.session.title = Some(title);
        chat.session.title_source = TitleSource::Generated;
    }
    if let Some(choice) = chat.session.composer.as_mut() {
        choice.origin = chosen.origin;
    }
    let files = caller.files(ToolFileKind::Required, brief.files).await?;
    let prompt = Prompt::carrying(brief.prompt, files.into_iter().map(|file| file.contents).collect());
    hub.insert_agent_chat(chat, caller.session.id.clone(), brief.follow, call, prompt, operation).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::tests::{hub_in, hub_in_again};
    use crate::scheduling::RunCaller;

    #[tokio::test]
    async fn a_hub_that_stops_after_the_write_leaves_the_first_prompt_for_its_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        hub.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
        let session = hub.session_get("s".into()).await.unwrap();
        let caller = Caller { hub: &hub, session: &session, from: RunCaller::made_up(), key: "key".into() };
        let params = json!({"arguments":{"prompt":"Review the parser","model_scale_level":1,"follow":true}});
        let (_, brief) = arguments(params.as_object().unwrap(), &"w".into()).unwrap();
        let operation = Operation::new([1; 32], [2; 32]);
        let (made, receipt) = create(&caller, "w".into(), brief, None, operation).await.unwrap();
        drop(hub);

        let hub = hub_in_again(dir.path());
        let follows = hub.store.get_session(&session.id).unwrap().session.follows;
        assert_eq!(follows.len(), 1);
        assert_eq!(receipt, Saved::FollowedChat(made.clone(), follows[0].id.clone()));
        assert_eq!(hub.recorded(operation).await.unwrap(), Some(receipt));
        let chat = hub.scheduled_session(&made).await.unwrap();
        assert_eq!(chat.view().borrow().prompts.len(), 1);
        let saved = hub.store.saved_session(&made).unwrap().queue;
        assert_eq!(saved.iter().map(|waiting| waiting.prompt.text.as_str()).collect::<Vec<_>>(), ["Review the parser"]);
    }
}
