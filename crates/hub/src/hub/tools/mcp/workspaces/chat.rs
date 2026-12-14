//! A direct start commits the chat and its first queued prompt together. Once committed the ordinary queue
//! takes over, including when a replacement hub starts before this one can wake the chat.
use protocol::client::admin::ModelTarget;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::link::Link;
use protocol::model::{Session, SessionId, ToolUseId, WorkspaceId};
use protocol::prompt::Prompt;
use protocol::worker::ToolFileKind;
use serde_json::{Map, Value, json};

use super::brief::{self, Brief};
use crate::error::internal;
use crate::hub::ready::ReadyWorkspace;
use crate::hub::tools::mcp::{Called, Caller, call_of, schema};
use crate::session::ChatSettings;
use crate::store::operations::{Operation, Saved};

pub(in crate::hub::tools::mcp) const NAME: &str = "start_chat";

const DESCRIPTION: &str = "Starts a chat in an existing workspace in this project. Chats in a workspace share its \
    files and branch. Write a self-contained prompt. The answer confirms the prompt is queued. Set follow to true \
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
        "inputSchema": schema::object(&["prompt"], fields),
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
            let (chat, saved) = create(caller, workspace, brief, call, operation).await?;
            let id = chat.id.clone();
            caller.hub.notify(HubNotice::Session(chat));
            caller.hub.send_the_hubs(&id).await;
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
) -> Result<(Session, Saved), ApiError> {
    let hub = caller.hub;
    let target = hub.project_target(&caller.session.workspace_id, &workspace).await?;
    ReadyWorkspace::new(target)?;
    let agent = brief.agent.unwrap_or_else(|| hub.new_chat_kind());
    let target = ModelTarget::Workspace(workspace.clone());
    let chosen = hub.settings_for_start(agent, target, brief.model, brief.effort, brief.mode).await?;
    let chat = hub.fresh_session(workspace, agent, ChatSettings::named(chosen)?)?;
    let files = caller.files(ToolFileKind::Required, brief.files).await?;
    let prompt = Prompt::carrying(brief.prompt, files.into_iter().map(|file| file.contents).collect());
    hub.insert_agent_chat(chat, caller.session.id.clone(), brief.follow, call, prompt, operation).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::stand_in_workers::{TIMEOUT, a_chat, hub_with_stand_in_workers, hub_with_stand_in_workers_reading};
    use crate::worker_link::WorkerLink;

    #[tokio::test]
    async fn a_hub_that_stops_after_the_write_leaves_the_first_prompt_for_its_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, _) = hub_with_stand_in_workers(dir.path());
        let (workspace, session) = a_chat(&hub).await;
        let link = WorkerLink::unconnected();
        let caller = Caller { hub: &hub, session: &session, link: &link, key: "key".into() };
        let params = json!({"arguments":{"prompt":"Review the parser","follow":true}});
        let (_, brief) = arguments(params.as_object().unwrap(), &workspace.id).unwrap();
        let operation = Operation { id: [1; 32], input: [2; 32] };
        let (made, receipt) = create(&caller, workspace.id, brief, None, operation).await.unwrap();
        let id = made.id;
        drop(hub);

        let (hub, asked) = hub_with_stand_in_workers_reading(dir.path(), crate::hub::tests::NO_GITHUB, true, |_| None);
        let chat = hub.store.get_session(&id).unwrap();
        assert_eq!(chat.session.queued[0].prompt.text, "Review the parser");
        let follows = hub.store.get_session(&session.id).unwrap().session.follows;
        assert_eq!(follows.len(), 1);
        assert_eq!(receipt, Saved::FollowedChat(id.clone(), follows[0].id.clone()));
        assert_eq!(hub.recorded(operation).await.unwrap(), Some(receipt));
        hub.start_queues().await;
        waiting::task::until(TIMEOUT, "the replacement hub to deliver the prompt", || {
            !asked.prompts_given(&id).is_empty()
        })
        .await;
        assert_eq!(asked.prompts_given(&id).len(), 1);
        assert!(hub.store.queue(&id).unwrap().is_empty());
    }
}
