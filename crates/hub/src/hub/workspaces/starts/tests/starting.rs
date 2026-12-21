//! Starting a workspace as a chat's agent asks, and reading what came of it.

use std::sync::Arc;

use protocol::event::{AgentRunState, EventBody, SessionEvent, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{AgentKind, Follow, FollowOf, Seq, Session, SessionId, StartedBy, Workspace, WorkspaceId};
use protocol::prompt::PromptFrom;
use protocol::worker::{Answer as _, Ask as _, StartWorkspace, WorkspaceStarted};

use super::super::super::naming::Names;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, opened, the_agent_says};
use crate::store::{PendingStart, StartRecorded};

/// Asking for `prompt` with nothing else chosen, keyed by the call `key`.
pub(super) fn asking(prompt: &str, key: &str) -> StartWorkspace {
    StartWorkspace {
        follow_chat: false,
        prompt: prompt.into(),
        attachments: Vec::new(),
        project_id: None,
        repository: None,
        agent: None,
        model: None,
        effort: None,
        mode: None,
        base_ref: None,
        provider: None,
        call: Some(key.into()),
        key: key.into(),
    }
}

/// As the worker of `chat`'s workspace asks.
pub(super) async fn start(hub: &Arc<Hub>, chat: &Session, asked: StartWorkspace) -> Result<WorkspaceStarted, String> {
    let link = hub.workers.lock().get(&chat.workspace_id).cloned().expect("the asking workspace's stand-in");
    let answered = hub.answer_ask(&chat.workspace_id, &link, chat.id.clone(), asked.into_ask()).await;
    let reply = answered.map_err(|refused| refused.message)?;
    Ok(WorkspaceStarted::read(reply).unwrap_or_else(|reply| panic!("a started workspace: {reply:?}")))
}

pub(super) fn started_one(answer: &WorkspaceStarted) -> WorkspaceId {
    let FollowOf::Start { workspace } = &answer.follow.of else { panic!("a start's follow: {answer:?}") };
    workspace.clone()
}

/// The chat the start made in `workspace`, once its agent has been given a prompt, with the prompts it was given.
pub(super) async fn given_a_prompt(hub: &Arc<Hub>, asked: &Asked, workspace: &WorkspaceId) -> (Session, Vec<Seq>) {
    let given = || {
        let chats = hub.store.list_sessions(workspace).unwrap_or_default();
        let Some(chat) = chats.into_iter().next() else { return Err("no chat yet".to_string()) };
        let prompts = asked.prompts_given(&chat.id);
        if prompts.is_empty() { Err(format!("{} given nothing yet", chat.id)) } else { Ok((chat, prompts)) }
    };
    waiting::task::until_ok(TIMEOUT, given).await
}

/// The chat's agent takes `prompt` in a turn it then ends.
pub(super) async fn takes(hub: &Arc<Hub>, asked: &Asked, chat: &SessionId, prompt: Seq) {
    let launched = asked.launches(chat).pop().expect("an agent was launched for it");
    let said = [
        opened(&launched.start),
        EventBody::PromptTaken { prompt },
        turn_ended(TurnOutcome::Success),
        EventBody::AgentState { state: AgentRunState::Idle },
    ];
    the_agent_says(hub, asked, chat, said).await;
}

pub(super) fn log(hub: &Hub, chat: &SessionId) -> Vec<SessionEvent> {
    hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap()
}

/// What each prompt recorded in the chat said, with who it was from.
pub(super) fn prompts(hub: &Hub, chat: &SessionId) -> Vec<(String, PromptFrom)> {
    let prompts = log(hub, chat).into_iter().filter_map(|event| {
        let EventBody::UserPrompt { prompt, from, .. } = event.body else { return None };
        Some((prompt.text, from))
    });
    prompts.collect()
}

/// The news the asking chat was given, once its agent has been given some.
pub(super) async fn told(hub: &Arc<Hub>, asked: &Asked, chat: &SessionId) -> Vec<String> {
    let given = || !asked.prompts_given(chat).is_empty();
    waiting::task::until(TIMEOUT, "the asking chat to be told", given).await;
    prompts(hub, chat)
        .into_iter()
        .filter(|(_, from)| matches!(from, PromptFrom::Follow { .. }))
        .map(|(said, _)| said)
        .collect()
}

pub(super) fn workspaces(hub: &Hub) -> usize {
    hub.store.list_workspaces(true).unwrap().len()
}

/// As an earlier hub leaves a start it stopped once its workspace was ready, before it found or made its chat: made,
/// with what `pending` says it sends, whose follow `asking` has.
pub(super) async fn left_ready(
    hub: &Arc<Hub>,
    asking: &Session,
    pending: impl FnOnce(PendingStart) -> PendingStart,
) -> Follow {
    let project = hub.store.get_project(&"r".into()).unwrap();
    let providers = hub.providers();
    let (provider_name, provider) = providers.for_new_workspace().unwrap();
    let (repository, placement) = hub.workspace_on(&project.id, None, provider.as_ref()).await.unwrap();
    let started_by = StartedBy::Session { session_id: asking.id.clone(), call: None };
    let workspace = hub.unmade_workspace(&repository, provider_name, started_by).await.unwrap();
    let follow = Follow {
        session_id: asking.id.clone(),
        workspace_id: asking.workspace_id.clone(),
        ..protocol::fixtures::start_follow("f-lisbon", workspace.id.as_str())
    };
    let start = pending(PendingStart {
        follow_chat: false,
        follow: follow.id.clone(),
        prompt: "Make the build faster".into(),
        files: Vec::new(),
        agent: AgentKind::Claude,
        model: None,
        speed: None,
        origin: None,
        effort: None,
        mode: None,
        session: None,
    });
    let (kept, mut names) = (placement.clone(), Names::new(None));
    let recording = move |store: &crate::store::Store, record: &Workspace| {
        store.record_start(record, &kept, &start, &follow, &"toolu_lisbon".into())
    };
    let StartRecorded::Started { workspace, follow } =
        hub.insert_under_a_name(&project, &mut names, workspace, recording).await.unwrap()
    else {
        panic!("started again");
    };
    let made = hub.prepare_new_workspace(&repository, &placement, *workspace, &mut names, None, provider.as_ref());
    hub.wait_for_setup(&made.await.unwrap().id).await;
    follow
}

pub(super) fn followed(follow: &Follow) -> WorkspaceId {
    let FollowOf::Start { workspace } = &follow.of else { panic!("a start's follow") };
    workspace.clone()
}
