use protocol::capability::approvals::ModeChoice;
use protocol::capability::settings::{Effort, Settings};
use protocol::client::sidebar::{Edit, EditOutcome, Icon, SectionId};
use protocol::client::{ApiError, ErrorCode};
use protocol::link::Link;
use protocol::model::{AgentKind, ModelName, StoppedBy, Title, Workspace, WorkspaceId, WorkspaceStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::super::{Called, Caller, call_of, messages};
use super::Control;
use crate::error::internal;
use crate::hub::Hub;
use crate::hub::ready::ReadyWorkspace;
use crate::store::operations::{Operation, Saved};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    CreateWorkspaceSection {
        name: String,
        icon: Option<Icon>,
    },
    RenameWorkspaceSection {
        section_id: SectionId,
        name: String,
        icon: Option<Icon>,
    },
    RemoveWorkspaceSection {
        section_id: SectionId,
    },
    ReorderWorkspaceSection {
        section_id: SectionId,
        before: Option<SectionId>,
    },
    MoveWorkspaceToSection {
        workspace: String,
        section_id: Option<SectionId>,
    },
    ChangeWorkspace {
        workspace: String,
        title: String,
    },
    ChangeChat {
        chat: String,
        title: Option<String>,
        model: Option<ModelName>,
        effort: Option<Effort>,
        mode: Option<ModeChoice>,
    },
    StopChat {
        chat: String,
    },
    CloseChat {
        chat: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        force: bool,
    },
    ReopenChat {
        chat: String,
    },
    ArchiveWorkspace {
        workspace: String,
        #[serde(default)]
        force: bool,
    },
    ArchiveSelfAfterTurn {},
    CancelSelfArchive {},
    RestoreWorkspace {
        workspace: String,
    },
}

impl Control {
    pub(in crate::hub::tools::mcp) async fn call(&self, caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
        let Some(Value::Object(args)) = params.get("arguments") else {
            return Called::error("invalid_input", "give the arguments as an object");
        };
        if let Some((name, _)) = args.iter().find(|(_, value)| value.is_null()) {
            return Called::error("invalid_input", format!("{name} cannot be null"));
        }
        let change = match serde_json::from_value::<Request>(json!({(self.name):args})) {
            Ok(change) => change,
            Err(e) => return Called::error("invalid_input", e.to_string()),
        };
        let saved = caller
            .write_chat(self.name, call_of(params).as_ref(), change, async |change, op| change.apply(caller, op).await)
            .await;
        match saved {
            Ok(Saved::Sidebar(EditOutcome::Created { id })) => Called::record(json!({"section_id":id})),
            Ok(Saved::Sidebar(EditOutcome::Applied)) => Called::record(json!({"applied":true})),
            Ok(Saved::Chat(id)) => Called::record(json!({"chat":Link::Chat(id).to_string()})),
            Ok(Saved::Workspace(id)) => Called::record(json!({"workspace":Link::Workspace(id).to_string()})),
            Ok(Saved::ArchiveAfterTurn(id)) => {
                let text = "Roundhouse will try to archive this workspace when you finish this turn successfully. \
                            If plans change, call cancel_self_archive before the turn ends.";
                let record = json!({"workspace":Link::Workspace(id).to_string(), "after_turn":text});
                Called { text: text.to_owned(), ..Called::record(record) }
            }
            Ok(Saved::NeedsForce(message)) | Err(ApiError { code: ErrorCode::NeedsForce, message, .. }) => {
                Called::error("needs_force", message)
            }
            Ok(Saved::Unconfirmed(pending)) => Called::error("unconfirmed", pending.message()),
            Ok(_) => messages::answer(Err(internal("wrong receipt for a chat or workspace change"))),
            Err(e) => messages::answer(Err(e)),
        }
    }
}

impl Request {
    async fn apply(self, caller: &Caller<'_>, op: Operation) -> Result<Saved, ApiError> {
        let hub = caller.hub;
        match self {
            Self::CreateWorkspaceSection { name, icon } => section(hub, op, Edit::Create { name, icon }).await,
            Self::RenameWorkspaceSection { section_id: id, name, icon } => {
                section(hub, op, Edit::Rename { id, name, icon }).await
            }
            Self::RemoveWorkspaceSection { section_id: id } => section(hub, op, Edit::Remove { id }).await,
            Self::ReorderWorkspaceSection { section_id: id, before } => {
                section(hub, op, Edit::Reorder { id, before }).await
            }
            Self::MoveWorkspaceToSection { workspace, section_id } => {
                section(hub, op, Edit::Move { workspace: workspace_id(&workspace)?, section: section_id }).await
            }
            Self::ChangeWorkspace { workspace: link, title } => {
                let target = ReadyWorkspace::new(other_workspace(caller, &link).await?)?;
                let renamed = op.run(hub.workspace_rename(target.id().clone(), &title)).await?;
                Ok(Saved::Workspace(renamed.id))
            }
            Self::ArchiveWorkspace { workspace, force } => archive(caller, op, &workspace, force).await,
            Self::ArchiveSelfAfterTurn {} => hub.archive_request(&caller.chat, caller.from, op, false).await,
            Self::CancelSelfArchive {} => hub.archive_request(&caller.chat, caller.from, op, true).await,
            Self::RestoreWorkspace { workspace } => restore(caller, op, &workspace).await,
            Self::ReopenChat { chat } => reopen(caller, op, &chat).await,
            Self::CloseChat { chat, force } => {
                let id = open_chat(caller, &chat).await?.id;
                op.run(hub.close_chat(id.clone(), force)).await?;
                Ok(Saved::Chat(id))
            }
            Self::StopChat { chat } => {
                let id = open_chat(caller, &chat).await?.id;
                let by = StoppedBy::Chat { chat: caller.chat.chat_id.clone() };
                op.run(hub.stop_chat(id.clone(), by)).await?;
                Ok(Saved::Chat(id))
            }
            Self::ChangeChat { chat, title, model, effort, mode } => {
                let target = open_chat(caller, &chat).await?;
                if model.is_none() && effort.is_none() && mode.is_none() {
                    let title = title.ok_or_else(|| {
                        ApiError::new(ErrorCode::InvalidRequest, "give a title, model, effort or mode")
                    })?;
                    let id = target.id.clone();
                    let title = Title::typed(&title)?;
                    op.run(hub.committing(move |store| store.retitle_chat(&id, &title, crate::store::Retitle::ByHand)))
                        .await?;
                } else {
                    let title = title.as_deref().map(Title::typed).transpose()?;
                    let id = target.id.clone();
                    let agent = hub.blocking(move |store| store.chat_selection(&id)).await?.agent;
                    let settings = settings(hub, agent, model, effort, mode)?;
                    op.run(hub.configure_chat(target.id.clone(), agent, settings, title)).await?;
                }
                Ok(Saved::Chat(target.id))
            }
        }
    }
}

async fn section(hub: &Hub, op: Operation, edit: Edit) -> Result<Saved, ApiError> {
    if let Edit::Create { icon: Some(Icon::Unknown), .. } | Edit::Rename { icon: Some(Icon::Unknown), .. } = &edit {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "Use an icon the tool lists, or leave it out."));
    }
    let outcome = op.run(hub.committing(move |store| store.edit_sidebar(&edit))).await?;
    match outcome {
        EditOutcome::Applied | EditOutcome::Created { .. } => Ok(Saved::Sidebar(outcome)),
        EditOutcome::MissingWorkspace => {
            Err(ApiError::new(ErrorCode::NotFound, "Use a workspace from list_workspaces."))
        }
        EditOutcome::MissingSection => {
            Err(ApiError::new(ErrorCode::NotFound, "Use a section from list_workspace_sections."))
        }
        EditOutcome::InvalidName => Err(ApiError::new(
            ErrorCode::InvalidRequest,
            format!("Give a name of 1 to {} characters.", Title::MOST_TYPED_CHARS),
        )),
    }
}

async fn restore(caller: &Caller<'_>, op: Operation, link: &str) -> Result<Saved, ApiError> {
    let hub = caller.hub;
    let target = other_workspace(caller, link).await?;
    if target.status != WorkspaceStatus::Archived {
        return Err(ApiError::new(ErrorCode::Conflict, "that workspace isn't archived"));
    }
    external(hub, op, Saved::Workspace(target.id.clone()), Box::pin(hub.workspace_restore(target.id))).await
}

async fn archive(caller: &Caller<'_>, op: Operation, link: &str, force: bool) -> Result<Saved, ApiError> {
    let hub = caller.hub;
    let id = workspace_id(link)?;
    if id == caller.chat.workspace_id {
        return Err(ApiError::new(ErrorCode::Conflict, "use archive_self_after_turn to archive your own workspace"));
    }
    ReadyWorkspace::new(hub.target_workspace(&id).await?)?;
    external(hub, op, Saved::Workspace(id.clone()), Box::pin(hub.workspace_archive(id, force))).await
}

async fn reopen(caller: &Caller<'_>, op: Operation, chat: &str) -> Result<Saved, ApiError> {
    let id = messages::chat_link(chat)?;
    if messages::other_chat(caller, &id).await?.is_open() {
        return Err(ApiError::new(ErrorCode::Conflict, "that chat is already open"));
    }
    op.run(caller.hub.reopen_chat(id.clone())).await?;
    Ok(Saved::Chat(id))
}

async fn open_chat(caller: &Caller<'_>, link: &str) -> Result<crate::store::Chat, ApiError> {
    messages::target(caller, &messages::chat_link(link)?).await
}

fn workspace_id(link: &str) -> Result<WorkspaceId, ApiError> {
    let Ok(Link::Workspace(id)) = link.parse() else {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "give a workspace link from list_workspaces"));
    };
    Ok(id)
}

async fn other_workspace(caller: &Caller<'_>, link: &str) -> Result<Workspace, ApiError> {
    let id = workspace_id(link)?;
    let own = &caller.chat.workspace_id;
    if &id == own {
        return Err(ApiError::new(ErrorCode::Conflict, "choose another workspace"));
    }
    caller.hub.target_workspace(&id).await
}

fn settings(
    hub: &Hub,
    kind: AgentKind,
    model: Option<ModelName>,
    effort: Option<Effort>,
    mode: Option<ModeChoice>,
) -> Result<Settings, ApiError> {
    let offer = hub.agent_offer(kind)?;
    let agent = &offer.description;
    // As for start_chat, choose from the static catalog when there is one. For a dynamic catalog
    // configure checks the live list for this particular chat.
    if let Some(catalog) = offer.static_catalog()
        && model.as_ref().is_some_and(|name| catalog.offer(name).is_none())
    {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "the agent doesn't offer that model here"));
    }
    let mode = mode
        .map(|choice| {
            choice
                .among(agent)
                .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "that agent doesn't offer that mode"))
        })
        .transpose()?;
    Ok(Settings { model, effort, mode, ..Settings::default() })
}

/// These operations also change something outside the store. Once begun, a retry
/// must never stop a later turn or undo a later archive or restore.
async fn external<T>(
    hub: &Hub,
    op: Operation,
    receipt: Saved,
    work: impl Future<Output = Result<T, ApiError>>,
) -> Result<Saved, ApiError> {
    let op = op.begin_control(hub).await?;
    let saved = match work.await {
        Ok(_) => receipt,
        Err(e) if e.code == ErrorCode::NeedsForce => Saved::NeedsForce(e.message),
        Err(e) => return Err(e),
    };
    op.save_control(hub, saved).await
}
