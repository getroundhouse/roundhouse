use std::sync::LazyLock;

use hub_telemetry::ReadKind;
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::reads::{ApprovalRead, ReadChat, ReadWorkspace};
use serde_json::{Map, Value, json};

use super::super::Caller;
use super::input::{Input, Transcript};
use super::{chats, diagnostics, files, projects, schemas, search, telemetry, transcript, workspaces};
use crate::hub::tools::mcp::Called;

#[derive(Debug, PartialEq, Eq)]
pub(in crate::hub::tools::mcp) struct Read {
    kind: Kind,
    definition: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Projects,
    Sections,
    List,
    Workspace,
    Diff,
    Chat,
    Transcript,
    Diagnostics,
    Telemetry(ReadKind),
    Search,
    ModelCatalog,
    ModelScale,
}

static READS: LazyLock<[Read; 13]> = LazyLock::new(|| {
    [
        Read { kind: Kind::Projects, definition: schemas::projects() },
        Read { kind: Kind::Sections, definition: schemas::sections() },
        Read { kind: Kind::List, definition: schemas::list() },
        Read { kind: Kind::Workspace, definition: schemas::workspace() },
        Read { kind: Kind::Diff, definition: schemas::diff() },
        Read { kind: Kind::Chat, definition: schemas::chat() },
        Read { kind: Kind::Transcript, definition: schemas::transcript() },
        Read { kind: Kind::Diagnostics, definition: schemas::diagnostics() },
        Read { kind: Kind::Telemetry(ReadKind::Schema), definition: schemas::catalog() },
        Read { kind: Kind::Telemetry(ReadKind::Query), definition: schemas::query() },
        Read { kind: Kind::Search, definition: schemas::search() },
        Read { kind: Kind::ModelCatalog, definition: schemas::model_catalog() },
        Read { kind: Kind::ModelScale, definition: schemas::model_scale() },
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

    fn input<'a>(&self, params: &'a Map<String, Value>) -> Result<Input<'a>, Value> {
        Input::read(params, &self.definition["inputSchema"]).map_err(|mut error| {
            if matches!(self.kind, Kind::Telemetry(_)) {
                error["code"] = json!("invalid_input");
            }
            error
        })
    }

    async fn run(&self, caller: &Caller<'_>, params: &Map<String, Value>) -> Result<Value, Value> {
        let input = self.input(params)?;
        let (hub, session) = (caller.hub, caller.session);
        let project_id = input.project_link("project")?;
        if let Some(id) = project_id.clone()
            && !hub.blocking(move |store| store.has_project(&id)).await.map_err(|e| problem("project", &e))?
        {
            return Err(
                json!({"code":"not_found","field":"project","message":"Use a project link from list_projects."}),
            );
        }
        let workspace_error = |e| problem("workspace", &e);
        let chat_error = |e| problem("chat", &e);
        match self.kind {
            Kind::Projects => projects::list(caller, input.project_link("after")?).await,
            Kind::Sections => super::sections::list(caller, input.field("after")?).await,
            Kind::List => {
                let page = hub.agent_workspaces(session, input.list(project_id)?).await.map_err(workspace_error)?;
                Ok(workspaces::list(&page))
            }
            Kind::Workspace => {
                let read = ReadWorkspace { workspace: input.workspace(&session.workspace_id)? };
                let workspace = hub.agent_workspace(session, read).await.map_err(workspace_error)?;
                Ok(workspaces::workspace(&workspace, true))
            }
            Kind::Diff => {
                let read = input.diff()?;
                let result = hub.agent_diff(read.clone()).await.map_err(workspace_error)?;
                files::diff(result, &read)
            }
            Kind::Chat => {
                let read = ReadChat { chat: input.chat(&session.id)? };
                let chat = hub.agent_chat(read).await.map_err(chat_error)?;
                let can_answer = chat.standing.chat != session.id
                    && chat.waiting.iter().any(|a| matches!(a, ApprovalRead::ChatQuestions { .. }))
                    && hub.ready_workspace(&chat.workspace).await.is_ok();
                Ok(chats::chat(&chat, can_answer))
            }
            Kind::Telemetry(kind) => telemetry::read(caller, &input, kind).await,
            Kind::Diagnostics => diagnostics::current(caller, &input).await,
            Kind::Transcript => {
                let read = match input.transcript(&session.id)? {
                    Transcript::Events { messages } => return diagnostics::events(caller, &input, messages).await,
                    Transcript::Prompts(request) => hub.agent_prompts(request).await,
                    Transcript::Conversation(request) => hub.agent_transcript(request).await,
                }
                .map_err(chat_error)?;
                transcript::transcript(read).ok_or_else(unsupported)
            }
            Kind::ModelCatalog | Kind::ModelScale => {
                super::models::read(caller, &input, project_id, self.kind == Kind::ModelScale).await
            }
            Kind::Search => {
                let query = input.search(project_id)?;
                let target = if query.workspace.is_some() { "workspace" } else { "chat" };
                let page = hub.agent_search(query).await.map_err(|e| problem(target, &e))?;
                search::results(&page).ok_or_else(unsupported)
            }
        }
    }
}

pub(super) fn unsupported() -> Value {
    json!({"code":"unsupported","message":"Update Roundhouse to use this tool."})
}

#[expect(clippy::wildcard_enum_match_arm, reason = "do not forward internal errors or private workspace details")]
pub(super) fn problem(target: &str, error: &ApiError) -> Value {
    match error.code {
        ErrorCode::NotFound => json!({"code":"not_found","message":format!("This hub has no such {target}.")}),
        ErrorCode::Unsupported => unsupported(),
        ErrorCode::InvalidRequest => {
            json!({"code":"invalid_input","message":"Check the arguments and the previous page."})
        }
        _ => json!({"code":"unknown","message":format!("Roundhouse couldn't read this {target}.")}),
    }
}
