//! A chat whose agent follows #7 of example/project through the chat's queue, with a stand-in for GitHub and a stand-in
//! worker in place of the agent's CLI, which asks as the worker's `follow_pull_requests` does.

use std::path::Path;
use std::sync::Arc;

use github::{PullRequestState, PullRequests, Script, StandIn};
use protocol::client::ApiError;
use protocol::event::{AgentRunState, EventBody, SessionEvent, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{Follow, PullRequestNumber, PullRequestSelection, RunId, Seq, SessionId, WorkspaceId};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::{
    Answer as _, Ask as _, FollowAnswer, PullRequestWaitUntil, StartFollow, WorkerAsk, WorkerRequest, WorkerResponse,
};

use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, a_chat, hub_with_stand_in_workers_reading, opened, the_agent_says};
use crate::hub::tests::pushed;

pub(super) struct Following {
    pub(super) hub: Arc<Hub>,
    pub(super) asked: Arc<Asked>,
    pub(super) github: PullRequests,
    pub(super) workspace: WorkspaceId,
    pub(super) chat: SessionId,
    serving: StandIn,
}

impl Following {
    /// With #7 open from the workspace's branch, its required check running, and the chat idle.
    pub(super) async fn new(dir: &Path) -> Self {
        Self::with_removal(dir, Ok(())).await
    }

    /// As [`Following::new`], with the worker answering `removal` when asked to remove the worktree.
    pub(super) async fn with_removal(dir: &Path, removal: Result<(), ApiError>) -> Self {
        let github = PullRequests::default();
        github.set(7, PullRequestState::Open);
        let serving = StandIn::with(Script { pull_requests: Some(github.clone()), ..Script::default() }).await;
        let scripted = move |request: &WorkerRequest| {
            let WorkerRequest::RemoveWorkspace(_) = request else { return None };
            Some(removal.clone().map(|()| WorkerResponse::Ok))
        };
        let (hub, asked) = hub_with_stand_in_workers_reading(dir, &serving.api(), false, scripted);
        let (workspace, chat) = a_chat(&hub).await;
        hub.branches_known(&workspace.id, pushed("head-7", "head-7", (0, 0))).await;
        Self { hub, asked, github, workspace: workspace.id, chat: chat.id, serving }
    }

    /// As a new hub on the same store has it, with the same GitHub, once this one has written what it observed.
    pub(super) async fn restarted(self, dir: &Path) -> Self {
        let Self { hub, github, workspace, chat, serving, .. } = self;
        hub.observations_written().await;
        drop(hub);
        let (hub, asked) = hub_with_stand_in_workers_reading(dir, &serving.api(), true, |_| None);
        // As its worker says once it's reached again.
        hub.branches_known(&workspace, pushed("head-7", "head-7", (0, 0))).await;
        Self { hub, asked, github, workspace, chat, serving }
    }

    /// As the agent's call `key` asks.
    pub(super) async fn start(&self, key: &str, until: PullRequestWaitUntil) -> Follow {
        self.start_asked(asked(key, until)).await
    }

    pub(super) async fn start_asked(&self, asked: StartFollow) -> Follow {
        self.answer(asked).await.follow
    }

    pub(super) async fn answer(&self, asked: StartFollow) -> FollowAnswer {
        let reply = self.ask(asked.into_ask()).await.unwrap();
        FollowAnswer::read(reply).unwrap_or_else(|reply| panic!("a follow: {reply:?}"))
    }

    pub(super) async fn ask(&self, ask: WorkerAsk) -> Result<protocol::worker::AskReply, protocol::client::ApiError> {
        let link = self.hub.workers.lock().get(&self.workspace).cloned().expect("the workspace's stand-in");
        self.hub.answer_ask(&self.workspace, &link, self.chat.clone(), ask).await
    }

    /// As anything reading the workspace's pull request does, with what that tells handed to the agent.
    pub(super) async fn read(&self) {
        self.hub.workspace_pull_request(self.workspace.clone()).await.unwrap();
        self.caught_up().await;
    }

    /// The chat takes what it's asked in turn, so asking it to send a prompt that isn't queued, which does nothing
    /// else, comes after it sends what the hub queued, and its delivery task hands the agent each in that order.
    pub(super) async fn caught_up(&self) {
        self.hub.session_send_queued(self.chat.clone(), "not queued".into()).await.unwrap();
        self.hub.live_session(&self.chat).await.unwrap().delivered().await;
    }

    /// The news the agent was given since it last took any, by the prompts' IDs, each taken in a turn it then ends.
    pub(super) async fn hears(&self) -> Vec<String> {
        let new = self.given_untaken().await;
        if new.is_empty() {
            return Vec::new();
        }
        self.takes(new.iter().map(|(seq, _)| *seq)).await;
        new.into_iter().map(|(_, id)| id).collect()
    }

    /// The person prompts the agent, which takes it in a turn it then ends.
    pub(super) async fn prompted(&self, text: &str) {
        let (prompt, _) = self.hub.session_prompt(self.chat.clone(), None, Prompt::new(text), None).await.unwrap();
        let given = || self.asked.prompts_given(&self.chat).contains(&prompt);
        waiting::task::until(TIMEOUT, "the prompt to be given", given).await;
        self.takes([prompt]).await;
    }

    /// The agent takes `prompts` in a turn it then ends. A run the hub launched for them says it opened its
    /// conversation first.
    async fn takes(&self, prompts: impl IntoIterator<Item = Seq>) {
        let launched = self.asked.launches(&self.chat);
        let mut said: Vec<EventBody> = Vec::new();
        if let Some(spec) = launched.last().filter(|spec| self.log().iter().all(|e| !opened_by(e, spec.run))) {
            said.push(opened(&spec.start));
        }
        said.extend(prompts.into_iter().map(|prompt| EventBody::PromptTaken { prompt }));
        said.extend([turn_ended(TurnOutcome::Success), EventBody::AgentState { state: AgentRunState::Idle }]);
        the_agent_says(&self.hub, &self.asked, &self.chat, said).await;
    }

    /// Each prompt telling news that's been sent and not taken, once the agent has been given every one.
    pub(super) async fn given_untaken(&self) -> Vec<(Seq, String)> {
        let given = || {
            let log = self.log();
            let given = self.asked.prompts_given(&self.chat);
            let sent: Vec<(Seq, String)> = news_sent(&log).filter(|(seq, _)| !taken(&log, *seq)).collect();
            match sent.iter().find(|(seq, _)| !given.contains(seq)) {
                Some(ungiven) => Err(format!("{ungiven:?} sent but not given, of {given:?}")),
                None => Ok(sent),
            }
        };
        waiting::task::until_ok(TIMEOUT, given).await
    }

    /// What every prompt telling news said, as the chat recorded it sent.
    pub(super) fn said(&self) -> Vec<String> {
        let log = self.log();
        let sent: Vec<Seq> = news_sent(&log).map(|(seq, _)| seq).collect();
        let said = log.iter().filter(|event| sent.contains(&event.seq));
        said.filter_map(|event| {
            let EventBody::UserPrompt { prompt, .. } = &event.body else { return None };
            Some(prompt.text.clone())
        })
        .collect()
    }

    pub(super) fn log(&self) -> Vec<SessionEvent> {
        self.hub.store.read_events(&self.chat, Seq::FIRST, 1000, u64::MAX, false).unwrap()
    }

    pub(super) fn queued(&self) -> Vec<String> {
        let queued = self.hub.store.get_session(&self.chat).unwrap().session.queued;
        queued.into_iter().map(|queued| queued.client_msg_id.as_str().to_string()).collect()
    }

    pub(super) fn follow(&self, follow: &Follow) -> Follow {
        self.hub.store.follow(&follow.id).unwrap()
    }
}

/// A follow of #7, as the agent's call `key` asks.
pub(super) fn asked(key: &str, until: PullRequestWaitUntil) -> StartFollow {
    StartFollow { pull_requests: seven(), until, timeout_seconds: None, call: Some(key.into()), key: key.into() }
}

pub(super) fn seven() -> PullRequestSelection {
    PullRequestSelection::try_from(vec![PullRequestNumber::try_from(7).unwrap()]).unwrap()
}

/// Each prompt telling a follow's news recorded as sent to the agent, by its ID.
pub(super) fn news_sent(log: &[SessionEvent]) -> impl Iterator<Item = (Seq, String)> + '_ {
    log.iter().filter_map(|event| {
        let EventBody::UserPrompt { client_msg_id: Some(id), from: PromptFrom::Follow { .. }, .. } = &event.body else {
            return None;
        };
        Some((event.seq, id.as_str().to_string()))
    })
}

fn taken(log: &[SessionEvent], seq: Seq) -> bool {
    log.iter().any(|event| matches!(event.body, EventBody::PromptTaken { prompt } if prompt == seq))
}

fn opened_by(event: &SessionEvent, run: RunId) -> bool {
    event.run == Some(run) && matches!(event.body, EventBody::AgentInit { .. })
}

/// The ID of the `count`th prompt telling `follow`'s news.
pub(super) fn news(follow: &Follow, count: u32) -> String {
    format!("follow:{}:{count}", follow.id)
}

#[tokio::test]
async fn a_durable_retry_after_restart_keeps_the_newer_follow_condition() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let first = || asked("first", PullRequestWaitUntil::RequiredChecks).into_ask();
    let link = following.hub.workers.lock().get(&following.workspace).cloned().unwrap();
    following
        .hub
        .answer_invocation(&following.workspace, &link, following.chat.clone(), first(), Some("first".into()))
        .await
        .unwrap();
    let changed = following.start("second", PullRequestWaitUntil::Merged).await;
    let restarted = following.restarted(dir.path()).await;
    let reply = restarted
        .hub
        .answer_invocation(&restarted.workspace, &link, restarted.chat.clone(), first(), Some("first".into()))
        .await
        .unwrap();
    let result = FollowAnswer::read(reply).unwrap();
    assert_eq!(result.follow.id, changed.id);
    assert_eq!(result.follow.of, changed.of);
}
