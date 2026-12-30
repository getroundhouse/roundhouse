//! A chat whose agent follows #7 of example/project, with a stand-in for GitHub and a stand-in worker, whose agent
//! takes what the hub sends it.

use std::path::Path;
use std::sync::Arc;

use github::{PullRequestState, PullRequests, Script, StandIn};
use protocol::event::{ChatEvent, EventBody, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{
    ChatId, FailedCheck, Follow, FollowNews, FollowUntil, PullRequestNumber, PullRequestSelection, Seq, WorkspaceId,
};
use protocol::prompt::PromptFrom;
use protocol::worker::{FollowAnswer, PullRequestWaitUntil, StartFollow, StopFollow};

use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, a_chat, hub_with_stand_in_workers_reading, the_agent_says};
use crate::hub::tests::pushed;

pub(super) struct Following {
    pub(super) hub: Arc<Hub>,
    asked: Arc<Asked>,
    pub(super) github: PullRequests,
    pub(super) workspace: WorkspaceId,
    pub(super) chat: ChatId,
    serving: StandIn,
}

impl Following {
    /// With #7 open from the workspace's branch, its required check running, and the chat idle.
    pub(super) async fn new(dir: &Path) -> Self {
        let github = PullRequests::default();
        github.set(7, PullRequestState::Open);
        let serving = StandIn::with(Script { pull_requests: Some(github.clone()), ..Script::default() }).await;
        let (hub, asked) = hub_with_stand_in_workers_reading(dir, &serving.api(), false);
        let (workspace, chat) = a_chat(&hub).await;
        hub.branches_known(&workspace.id, pushed("head-7", "head-7", (0, 0))).await;
        Self { hub, asked, github, workspace: workspace.id, chat: chat.id, serving }
    }

    /// As a new hub on the same store has it, with the same GitHub, once this one has written what it observed.
    pub(super) async fn restarted(self, dir: &Path) -> Self {
        let Self { hub, asked, github, workspace, chat, serving } = self;
        hub.observations_written().await;
        hub.stop().await;
        // A read it began could still write to the store, as no process could that had exited.
        let gone = Arc::downgrade(&hub);
        drop((hub, asked));
        waiting::task::wait("the hub's last read to end", || gone.strong_count() == 0).await;
        let (hub, asked) = hub_with_stand_in_workers_reading(dir, &serving.api(), true);
        // As its worker says once it's reached again.
        hub.branches_known(&workspace, pushed("head-7", "head-7", (0, 0))).await;
        Self { hub, asked, github, workspace, chat, serving }
    }

    /// As the agent's call `key` asks.
    pub(super) async fn start(&self, key: &str, until: PullRequestWaitUntil) -> Follow {
        self.answer(asked(key, until)).await.follow
    }

    pub(super) async fn answer(&self, asked: StartFollow) -> FollowAnswer {
        self.hub.start_pull_request_follow(&self.workspace, self.chat.clone(), asked).await.unwrap()
    }

    /// As the agent asks.
    pub(super) async fn stop(&self, follow: &Follow) -> Follow {
        self.hub.stop_follow(&self.chat, StopFollow { follow: follow.id.clone() }).await.unwrap().follow
    }

    /// As anything reading the workspace's pull request does. Returns once the chat has what that tells.
    pub(super) async fn read(&self) {
        self.hub.workspace_pull_request(self.workspace.clone()).await.unwrap();
    }

    /// The news sent since the agent's last turn, by the prompts' IDs, once it has taken it all in a turn that then
    /// ends.
    pub(super) async fn hears(&self) -> Vec<String> {
        let log = self.log();
        let last_turn = log.iter().rfind(|event| matches!(event.body, EventBody::TurnEnded { .. }));
        let since = last_turn.map(|event| event.seq);
        let (sent, ids): (Vec<_>, Vec<_>) =
            news_sent(&log).filter(|(seq, ..)| Some(*seq) > since).map(|(seq, id, _)| (seq, id)).unzip();
        if !sent.is_empty() {
            let taken = sent.into_iter().map(|prompt| EventBody::PromptTaken { prompt });
            let said = taken.chain([turn_ended(TurnOutcome::Success)]);
            the_agent_says(&self.hub, &self.asked, &self.chat, said).await;
        }
        ids
    }

    /// What every prompt telling news said.
    pub(super) fn said(&self) -> Vec<String> {
        news_sent(&self.log()).map(|(_, _, said)| said).collect()
    }

    pub(super) fn prompts(&self) -> Vec<serde_json::Value> {
        self.log()
            .iter()
            .filter_map(|event| {
                let EventBody::UserPrompt { from, .. } = &event.body else { return None };
                protocol::worker::reads::follow_prompt(from)
            })
            .collect()
    }

    fn log(&self) -> Vec<ChatEvent> {
        self.hub.store.read_events(&self.chat, Seq::FIRST, 1000, u64::MAX, false).unwrap()
    }

    pub(super) fn follow(&self, follow: &Follow) -> Follow {
        self.hub.store.follow(&follow.id).unwrap()
    }

    pub(super) fn open(&self) -> Vec<Follow> {
        self.hub.store.open_follows(&self.chat).unwrap()
    }
}

/// A follow of #7, as the agent's call `key` asks.
pub(super) fn asked(key: &str, until: PullRequestWaitUntil) -> StartFollow {
    let seven = PullRequestSelection::try_from(vec![number(7)]).unwrap();
    StartFollow { pull_requests: seven, until, timeout_seconds: None, call: Some(key.into()), key: key.into() }
}

pub(super) fn number(number: u64) -> PullRequestNumber {
    PullRequestNumber::try_from(number).unwrap()
}

/// Each prompt telling a follow's news, with its ID and what it said.
fn news_sent(log: &[ChatEvent]) -> impl Iterator<Item = (Seq, String, String)> + '_ {
    log.iter().filter_map(|event| {
        let EventBody::UserPrompt { client_msg_id: Some(id), prompt, from: PromptFrom::Follow { .. }, .. } =
            &event.body
        else {
            return None;
        };
        Some((event.seq, id.as_str().to_string(), prompt.text.clone()))
    })
}

/// The ID of the `count`th prompt telling `follow`'s news.
pub(super) fn news(follow: &Follow, count: u32) -> String {
    format!("follow:{}:{count}", follow.id)
}

pub(super) fn failure(until: FollowUntil, early: bool) -> FollowNews {
    let name = if early { "test" } else { "checks" };
    FollowNews::CheckFailure {
        pull_request: number(7),
        checks: vec![FailedCheck {
            name: name.into(),
            source: "app:Some(1)/workflow:workflow".into(),
            required: Some(!early),
        }],
        check_revision: Some("head-7".into()),
        until,
        early,
    }
}
