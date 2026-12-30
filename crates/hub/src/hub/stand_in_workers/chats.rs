use std::sync::Arc;
use std::time::Duration;

use protocol::capability::Report;
use protocol::client::ApiError;
use protocol::client::chats::{ChatCreate, InitialSettings};
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{
    AgentAccount, AgentKind, AttachmentId, CacheRequest, ChatId, PromptCache, Seq, Workspace, WorkspaceId,
};
use protocol::prompt::Prompt;
use protocol::worker::one_off::CheckTitle;
use protocol::worker::{AccountFor, AgentSpec, TitleReply};
use test_worker::{ExecutionCommand, WorkerAnswer};

use super::super::Hub;
use super::super::observations::{ChatCache, ChatKey};
use super::provider::Asked;
use crate::hub::new_id;
use crate::scheduling::Timing;
use crate::store::Chat;

pub(in super::super) async fn a_chat(hub: &Arc<Hub>) -> (Workspace, Chat) {
    let workspace = hub.workspace_create("r".into(), None, None, None).await.expect("a stand-in makes the worktree");
    let chat = create_chat(hub, &workspace.id, AgentKind::Claude).await;
    (workspace, chat)
}

pub(in super::super) async fn create_chat(hub: &Arc<Hub>, workspace: &WorkspaceId, agent: AgentKind) -> Chat {
    let client = crate::hub::tests::chats(hub);
    let id = ChatId::from(new_id());
    let request = ChatCreate {
        id: id.clone(),
        request_id: new_id().into(),
        workspace_id: workspace.clone(),
        agent,
        settings: InitialSettings::default(),
    };
    client.create(request).await.unwrap().expect("a new chat");
    hub.store.chat(&id).unwrap()
}

/// Sends it now, for the model the chat has unless it says another. Returns once it's saved, with its place in the
/// chat's log.
pub(in super::super) async fn sends(hub: &Arc<Hub>, chat: &ChatId, prompt: Prompt<AttachmentId>) -> Seq {
    let prompt = if prompt.selection.is_some() {
        prompt
    } else {
        prompt.with_selection(hub.store.chat_settings(chat).unwrap().0)
    };
    let sent = hub.submit_prompt(chat.clone(), new_id().into(), prompt, Timing::Now, None).await;
    sent.expect("a prompt the hub takes").at.expect("one sent now is in the log")
}

impl Asked {
    /// Each prompt handed to the chat's worker, in order, by its place in the chat's log.
    pub(in super::super) fn prompts_given(&self, chat: &ChatId) -> Vec<Seq> {
        let hub = self.hub();
        let workspace = hub.store.chat_workspace(chat).expect("a chat");
        let given = self.worker(&workspace).commanded().into_iter().filter_map(|(to, command)| {
            let ExecutionCommand::Deliver(delivery) = command else { return None };
            (to == *chat).then_some(delivery.id)
        });
        given.filter_map(|id| hub.store.scheduled_prompt(chat, &id)?.logged).collect()
    }

    /// The path and bytes of each file that came with the prompt of the turn the chat's agent is on.
    pub(in super::super) async fn files_given(&self, chat: &ChatId) -> Vec<(String, Vec<u8>)> {
        let given = self.turns.step(chat, |turn| {
            let files = turn.prompt.files.iter();
            files.map(|file| (file.path.clone(), turn.attachment_bytes(&file.path).expect("its bytes"))).collect()
        });
        given.await
    }

    pub(in super::super) fn launches(&self, chat: &ChatId) -> Vec<AgentSpec> {
        self.agents.started_specs().into_iter().filter(|spec| spec.chat_id == *chat).collect()
    }
}

/// As its agent would, once it's running. Returns once the hub has recorded it. An agent takes a prompt by itself
/// unless it's on a turn already, when it takes one as it says so here.
#[expect(clippy::wildcard_enum_match_arm, reason = "it says the rest whether it's on a turn or not")]
pub(in super::super) async fn the_agent_says(
    hub: &Arc<Hub>,
    asked: &Asked,
    chat: &ChatId,
    said: impl IntoIterator<Item = EventBody>,
) {
    for body in said {
        match body {
            EventBody::PromptTaken { prompt } => takes(hub, asked, chat, prompt).await,
            ended @ EventBody::TurnEnded { .. } => asked.turns.end(chat, ended).await,
            // It says so itself as its turn ends.
            EventBody::AgentState { state: AgentRunState::Idle } => {}
            body => {
                waiting::task::wait("the agent to be running", || asked.agents.say(chat, body.clone())).await;
            }
        }
    }
    recorded(hub, asked, chat).await;
}

async fn takes(hub: &Hub, asked: &Asked, chat: &ChatId, prompt: Seq) {
    let taken = async {
        loop {
            asked.turns.step(chat, |turn| drop(turn.try_steer())).await;
            recorded(hub, asked, chat).await;
            let log = hub.store.read_events(chat, prompt, u32::MAX, u64::MAX, false).expect("the chat's log");
            if log.iter().any(|event| event.body == EventBody::PromptTaken { prompt }) {
                return;
            }
        }
    };
    waiting::task::for_signal("the agent to take the prompt", taken).await;
}

async fn recorded(hub: &Hub, asked: &Asked, chat: &ChatId) {
    let workspace = hub.store.chat_workspace(chat).expect("a chat");
    waiting::task::for_signal("the hub to record it all", asked.worker(&workspace).recorded()).await;
    // The chat tells everyone what it recorded before it takes anything else.
    let _ = asked.hub().scheduler(chat).await.expect("a chat").reconsider().await;
}

/// Far longer than anything here takes with a stand-in, so only what never comes runs out of it.
pub(in super::super) const TIMEOUT: Duration = waiting::LIMIT;

/// Its agent makes the request `asking`, if any, of its model. Returns the launch that ran last, whose agent took it.
pub(in super::super) async fn a_turn(
    hub: &Arc<Hub>,
    asked: &Asked,
    chat: &ChatId,
    prompt: Prompt<AttachmentId>,
    asking: Option<CacheRequest>,
) -> AgentSpec {
    let prompt = sends(hub, chat, prompt).await;
    the_agent_says(hub, asked, chat, [EventBody::PromptTaken { prompt }]).await;
    if let Some(request) = asking {
        the_agent_reports(hub, asked, chat, Report::Cache { request }).await;
    }
    the_agent_says(hub, asked, chat, [turn_ended(TurnOutcome::Success)]).await;
    asked.launches(chat).pop().expect("an agent was launched to give it to")
}

pub(in super::super) async fn the_agent_reports(hub: &Arc<Hub>, asked: &Asked, chat: &ChatId, report: Report) {
    waiting::task::wait("the agent to be running", || asked.agents.report(chat, report.clone())).await;
    recorded(hub, asked, chat).await;
}

pub(in super::super) fn first_prompt(call: &CheckTitle) -> Option<String> {
    let context: serde_json::Value = serde_json::from_str(&call.context).ok()?;
    context["first_prompt"].as_str().map(str::to_owned)
}

pub(in super::super) fn first_reply(name: &str) -> TitleReply {
    let title = serde_json::json!({"chat":name,"goal":name,"focus":null,"transition":"same"}).to_string();
    TitleReply { title }
}

pub(in super::super) fn workspace_reply(title: &str) -> TitleReply {
    TitleReply { title: serde_json::json!({"workspace":title}).to_string() }
}

pub(in super::super) fn titling(
    asked: &Asked,
    workspace: &WorkspaceId,
    title: impl Fn(&CheckTitle) -> Result<String, ApiError> + Send + Sync + 'static,
) {
    asked.worker(workspace).on(move |call: &CheckTitle| {
        let response = title(call)
            .map(|title| if first_prompt(call).is_some() { first_reply(&title) } else { workspace_reply(&title) });
        Some(WorkerAnswer::Now(response))
    });
}

pub(in super::super) fn logged_in(
    asked: &Asked,
    workspace: &WorkspaceId,
    machine: impl Fn(&AccountFor) -> Result<AgentAccount, ApiError> + Send + Sync + 'static,
) {
    asked.worker(workspace).on(move |call: &AccountFor| Some(WorkerAnswer::Now(machine(call))));
}

pub(in super::super) fn logged_in_as(email: &str, plan: &str) -> AgentAccount {
    AgentAccount {
        id: Some(format!("claude-{email}").into()),
        logged_in: true,
        model_provider: Some("Anthropic API".to_string()),
        plan: Some(plan.to_string()),
        login: Some("Claude account".to_string()),
        email: Some(email.to_string()),
    }
}

/// What the hub says the agent's model holds of `chat`'s conversation.
pub(in super::super) fn cache_held(hub: &Hub, chat: &ChatId) -> Option<PromptCache> {
    let of = ChatKey { workspace_id: hub.store.chat_workspace(chat).unwrap(), chat_id: chat.clone() };
    hub.observations.value_of::<ChatCache>(&of).and_then(|cache| cache.held)
}
