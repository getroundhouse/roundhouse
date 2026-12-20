use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::capability::conversation::Start;
use protocol::capability::settings::Settings;
use protocol::capability::{Control, Report};
use protocol::client::ApiError;
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{
    AgentAccount, AgentKind, AgentSessionId, AttachmentId, CacheRequest, PromptCache, RunId, Seq, Session, SessionId,
    Workspace, WorkspaceId,
};
use protocol::prompt::Prompt;
use protocol::worker::{AccountFor, AgentSpec, TitleFor, TitleReply, WorkerRequest, WorkerResponse};

use super::super::Hub;
use super::super::observations::{SessionCache, SessionKey};
use super::super::tests::flushed;
use super::provider::Asked;
use crate::session::Item;
use crate::worker_link::Answer;

pub(in super::super) async fn a_chat(hub: &Arc<Hub>) -> (Workspace, Session) {
    let workspace = hub.workspace_create("r".into(), None, None, None).await.expect("a stand-in makes the worktree");
    let unchanged = Settings::default();
    let chat = hub.session_create(workspace.id.clone(), AgentKind::Claude, unchanged, None).await.expect("a new chat");
    (workspace, chat)
}

impl Asked {
    pub(in super::super) fn prompts_given(&self, session: &SessionId) -> Vec<Seq> {
        self.requests(|request| {
            let WorkerRequest::AgentControl(asked) = request else { return None };
            let Control::Prompt { seq, .. } = asked.control else { return None };
            (asked.session_id == *session).then_some(seq)
        })
    }

    pub(in super::super) fn compactions_given(&self, session: &SessionId) -> Vec<Seq> {
        self.requests(|request| {
            let WorkerRequest::AgentControl(asked) = request else { return None };
            let Control::Compact { asked: seq, .. } = asked.control else { return None };
            (asked.session_id == *session).then_some(seq)
        })
    }

    pub(in super::super) fn launches(&self, session: &SessionId) -> Vec<AgentSpec> {
        self.requests(|request| {
            let WorkerRequest::AgentStart(spec) = request else { return None };
            (spec.session_id == *session).then(|| spec.clone())
        })
    }
}

pub(in super::super) async fn the_agent_says(
    hub: &Arc<Hub>,
    asked: &Asked,
    session: &SessionId,
    said: impl IntoIterator<Item = EventBody>,
) {
    let run = last_started(asked, session).expect("only an agent that was started says anything");
    for body in said {
        hub.route(
            session,
            Item::Event { run, body: Box::new(body), raw: None, attachments: Vec::new(), seq: None, timing: None },
        )
        .await;
    }
    flushed(&hub.live_session(session).await.expect("a chat that's there")).await;
}

fn last_started(asked: &Asked, session: &SessionId) -> Option<RunId> {
    asked.launches(session).pop().map(|spec| spec.run)
}

/// Far longer than anything here takes with a stand-in, so only what never comes runs out of it.
pub(in super::super) const TIMEOUT: Duration = Duration::from_secs(10);

/// Returns the launch whose agent took it, which is the one that ran last.
pub(in super::super) async fn a_turn(
    hub: &Arc<Hub>,
    asked: &Asked,
    session: &SessionId,
    prompt: Prompt<AttachmentId>,
    asking: Option<CacheRequest>,
) -> AgentSpec {
    let before = asked.launches(session).len();
    let (seq, _) = hub.session_prompt(session.clone(), None, prompt, None).await.expect("a prompt the hub takes");
    let given = || {
        let given = asked.prompts_given(session);
        if given.contains(&seq) { Ok(()) } else { Err(format!("the agent was given only {given:?}")) }
    };
    waiting::task::until_ok(TIMEOUT, given).await;
    let launches = asked.launches(session);
    let spec = launches.last().expect("an agent was launched to give it to").clone();
    if launches.len() > before {
        the_agent_says(hub, asked, session, [opened(&spec.start)]).await;
    }
    if let Some(request) = asking {
        the_agent_asks_its_model(hub, asked, session, request).await;
    }
    let ended = [
        EventBody::PromptTaken { prompt: seq },
        turn_ended(TurnOutcome::Success),
        EventBody::AgentState { state: AgentRunState::Idle },
    ];
    the_agent_says(hub, asked, session, ended).await;
    spec
}

pub(in super::super) fn opened(start: &Start) -> EventBody {
    let conversation = match start {
        Start::New { conversation: Some(conversation) }
        | Start::Handoff { conversation: Some(conversation), .. }
        | Start::Resume { conversation } => conversation.clone(),
        Start::New { conversation: None }
        | Start::Handoff { conversation: None, .. }
        | Start::Fork { .. }
        | Start::Import { .. } => AgentSessionId::from("a-new-conversation"),
    };
    protocol::fixtures::conversation_opened(conversation)
}

/// Updates the workspace's stand-in worker hook so subsequent requests hit `first` before built-in defaults.
pub(in super::super) fn answering_first(
    hub: &Hub,
    workspace: &WorkspaceId,
    asked: &Arc<Asked>,
    first: impl Fn(&WorkerRequest) -> Option<Result<WorkerResponse, ApiError>> + Send + 'static,
) {
    answering_first_in_time(hub, workspace, asked, move |request| first(request).map(Answer::Now));
}

pub(in super::super) fn answering_first_in_time(
    hub: &Hub,
    workspace: &WorkspaceId,
    asked: &Arc<Asked>,
    first: impl Fn(&WorkerRequest) -> Option<Answer> + Send + 'static,
) {
    let instance_id = hub.store.get_workspace(workspace).expect("workspace exists").instance_id;
    let first = Mutex::new(first);
    asked.registry.worker(&instance_id).on_request(Arc::new(move |request| {
        let answer = (first.lock())(request)?;
        Some(match answer {
            Answer::Now(outcome) => test_worker::WorkerAnswer::Now(outcome),
            Answer::Later(later) => test_worker::WorkerAnswer::Later(later),
        })
    }));
}

pub(in super::super) fn titling(
    hub: &Hub,
    workspace: &WorkspaceId,
    asked: &Arc<Asked>,
    title: impl Fn(&TitleFor) -> Result<String, ApiError> + Send + 'static,
) {
    answering_first(hub, workspace, asked, move |request| {
        let WorkerRequest::TitleFor(call) = request else { return None };
        Some(title(call).map(|title| WorkerResponse::Title(TitleReply { title })))
    });
}

pub(in super::super) fn logged_in(
    hub: &Hub,
    workspace: &WorkspaceId,
    asked: &Arc<Asked>,
    machine: impl Fn(&AccountFor) -> Result<AgentAccount, ApiError> + Send + 'static,
) {
    answering_first(hub, workspace, asked, move |request| {
        let WorkerRequest::AccountFor(call) = request else { return None };
        Some(machine(call).map(WorkerResponse::Account))
    });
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
pub(in super::super) fn cache_held(hub: &Hub, chat: &Session) -> Option<PromptCache> {
    let of = SessionKey { workspace_id: chat.workspace_id.clone(), session_id: chat.id.clone() };
    hub.observations.value_of::<SessionCache>(&of).and_then(|cache| cache.held)
}

async fn the_agent_asks_its_model(hub: &Arc<Hub>, asked: &Asked, session: &SessionId, request: CacheRequest) {
    the_agent_reports(hub, asked, session, Report::Cache { request }).await;
}

pub(in super::super) async fn the_agent_reports(hub: &Arc<Hub>, asked: &Asked, session: &SessionId, report: Report) {
    let run = last_started(asked, session).expect("only an agent that was started reports anything");
    hub.route(session, Item::Report { run, report, seq: None, timing: None }).await;
    flushed(&hub.live_session(session).await.expect("a chat that's there")).await;
}
