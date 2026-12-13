use std::sync::LazyLock;

use protocol::client::{ApiError, ErrorCode};
use protocol::worker::reads::{ReadChat, ReadWorkspace};
use serde_json::{Map, Value, json};

use super::super::Caller;
use super::input::{Input, Transcript};
use super::{chats, files, schemas, search, transcript, workspaces};
use crate::hub::tools::mcp::Called;

#[derive(Debug, PartialEq, Eq)]
pub(in crate::hub::tools::mcp) struct Read {
    kind: Kind,
    definition: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    List,
    Workspace,
    Diff,
    Chat,
    Transcript,
    Search,
}

static READS: LazyLock<[Read; 6]> = LazyLock::new(|| {
    [
        Read { kind: Kind::List, definition: schemas::list() },
        Read { kind: Kind::Workspace, definition: schemas::workspace() },
        Read { kind: Kind::Diff, definition: schemas::diff() },
        Read { kind: Kind::Chat, definition: schemas::chat() },
        Read { kind: Kind::Transcript, definition: schemas::transcript() },
        Read { kind: Kind::Search, definition: schemas::search() },
    ]
});

pub(in crate::hub::tools::mcp) fn definitions() -> impl Iterator<Item = Value> {
    READS.iter().map(|read| read.definition.clone())
}

impl Read {
    pub(in crate::hub::tools::mcp) fn named(name: &str) -> Option<&'static Self> {
        READS.iter().find(|read| read.definition["name"] == name)
    }

    pub(in crate::hub::tools::mcp) async fn call(&self, caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
        match self.run(caller, params).await {
            Ok(body) => Called::record(body),
            Err(problem) => Called::failed(problem.to_string()),
        }
    }

    async fn run(&self, caller: &Caller<'_>, params: &Map<String, Value>) -> Result<Value, Value> {
        let input = Input::read(params, &self.definition["inputSchema"])?;
        let (hub, session) = (caller.hub, caller.session);
        let workspace_error = |e| problem("workspace", &e);
        let chat_error = |e| problem("chat", &e);
        match self.kind {
            Kind::List => {
                let page = hub.agent_workspaces(session, input.list()?).await.map_err(workspace_error)?;
                Ok(workspaces::list(&page))
            }
            Kind::Workspace => {
                let read = ReadWorkspace { workspace: input.workspace()? };
                let workspace = hub.agent_workspace(session, read).await.map_err(workspace_error)?;
                Ok(workspaces::workspace(&workspace, true))
            }
            Kind::Diff => {
                let read = input.diff()?;
                let result = hub.agent_diff(session, read.clone()).await.map_err(workspace_error)?;
                files::diff(result, &read)
            }
            Kind::Chat => {
                let read = ReadChat { chat: input.chat(&session.id)? };
                let chat = hub.agent_chat(session, read).await.map_err(chat_error)?;
                Ok(chats::chat(&chat))
            }
            Kind::Transcript => {
                let read = match input.transcript(&session.id)? {
                    Transcript::Prompts(request) => hub.agent_prompts(session, request).await,
                    Transcript::Conversation(request) => hub.agent_transcript(session, request).await,
                }
                .map_err(chat_error)?;
                transcript::transcript(read).ok_or_else(unsupported)
            }
            Kind::Search => {
                let query = input.search()?;
                let target = if query.workspace.is_some() { "workspace" } else { "chat" };
                let page = hub.agent_search(session, query).await.map_err(|e| problem(target, &e))?;
                search::results(&page).ok_or_else(unsupported)
            }
        }
    }
}

fn unsupported() -> Value {
    json!({"code":"unsupported","message":"Update Roundhouse to use this tool."})
}

#[expect(clippy::wildcard_enum_match_arm, reason = "do not forward internal errors or private workspace details")]
fn problem(target: &str, error: &ApiError) -> Value {
    match error.code {
        ErrorCode::NotFound => json!({"code":"not_found","message":format!("This project has no such {target}.")}),
        ErrorCode::Unsupported => unsupported(),
        ErrorCode::InvalidRequest => {
            json!({"code":"invalid_input","message":"Check the arguments and the previous page."})
        }
        _ => json!({"code":"unknown","message":format!("Roundhouse couldn't read this {target}.")}),
    }
}
