use std::sync::LazyLock;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::SessionId;
use protocol::worker::Ask;
use protocol::worker::reads::{ReadChat, ReadWorkspace};
use serde_json::{Map, Value, json};

use super::input::{Input, Transcript};
use super::{chats, files, schemas, transcript, workspaces};
use crate::asks::{Asks, Unheard};
use crate::tools::mcp::Called;

#[derive(Debug, PartialEq, Eq)]
pub(in crate::tools) struct Read {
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
}

static READS: LazyLock<[Read; 5]> = LazyLock::new(|| {
    [
        Read { kind: Kind::List, definition: schemas::list() },
        Read { kind: Kind::Workspace, definition: schemas::workspace() },
        Read { kind: Kind::Diff, definition: schemas::diff() },
        Read { kind: Kind::Chat, definition: schemas::chat() },
        Read { kind: Kind::Transcript, definition: schemas::transcript() },
    ]
});

pub(in crate::tools) fn definitions() -> impl Iterator<Item = Value> {
    READS.iter().map(|read| read.definition.clone())
}

impl Read {
    pub(in crate::tools) fn named(name: &str) -> Option<&'static Self> {
        READS.iter().find(|read| read.definition["name"] == name)
    }

    pub(in crate::tools) async fn call(&self, asks: &Asks, caller: &SessionId, params: &Map<String, Value>) -> Called {
        match self.run(asks, caller, params).await {
            Ok(body) => Called::record(body),
            Err(problem) => Called::failed(problem.to_string()),
        }
    }

    async fn run(&self, asks: &Asks, caller: &SessionId, params: &Map<String, Value>) -> Result<Value, Value> {
        let input = Input::read(params, &self.definition["inputSchema"])?;
        match self.kind {
            Kind::List => Ok(workspaces::list(&ask(asks, caller, input.list()?, "workspace").await?)),
            Kind::Workspace => {
                let read = ReadWorkspace { workspace: input.workspace()? };
                Ok(workspaces::workspace(&ask(asks, caller, read, "workspace").await?, true))
            }
            Kind::Diff => {
                let read = input.diff()?;
                let result = ask(asks, caller, read.clone(), "workspace").await?;
                files::diff(result, &read)
            }
            Kind::Chat => {
                let read = ReadChat { chat: input.chat(caller)? };
                Ok(chats::chat(&ask(asks, caller, read, "chat").await?))
            }
            Kind::Transcript => {
                let read = match input.transcript(caller)? {
                    Transcript::Prompts(request) => ask(asks, caller, request, "chat").await?,
                    Transcript::Conversation(request) => ask(asks, caller, request, "chat").await?,
                };
                transcript::transcript(read).ok_or_else(unsupported)
            }
        }
    }
}

fn unsupported() -> Value {
    json!({"code":"unsupported","message":"Update the hub and worker to use this tool."})
}

async fn ask<A: Ask>(asks: &Asks, caller: &SessionId, request: A, target: &str) -> Result<A::Answer, Value> {
    match asks.heard(caller.clone(), request).await {
        Ok(Ok(value)) => Ok(value),
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "do not forward internal errors or private workspace details"
        )]
        Ok(Err(ApiError { code, .. })) => Err(match code {
            ErrorCode::NotFound => json!({"code":"not_found","message":format!("This project has no such {target}.")}),
            ErrorCode::Unsupported => unsupported(),
            ErrorCode::InvalidRequest => {
                json!({"code":"invalid_input","message":"Check the arguments and the previous page."})
            }
            _ => json!({"code":"unknown","message":format!("Roundhouse couldn't read this {target}.")}),
        }),
        Err(Unheard::Late(_)) => Err(json!({"code":"timeout","message":"Roundhouse did not answer within a minute."})),
        Err(Unheard::Gone | Unheard::Uncertain) => {
            Err(json!({"code":"hub_disconnected","message":"Roundhouse's hub went away before it answered."}))
        }
    }
}
