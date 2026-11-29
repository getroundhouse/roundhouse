//! What a chat does with a stop, an approval's answer and what it was sent while its workspace's worker can't be
//! reached: each is answered at once, and what has to reach the agent does once the worker can be reached, as the
//! delivery task of [`crate::session`] has it.

use std::sync::Arc;
use std::time::Duration;

use protocol::capability::approvals::Requests;
use protocol::capability::{Capabilities, Control};
use protocol::event::EventBody;
use protocol::fixtures::{allow_once, approval_request, to_run};
use protocol::model::{Seq, SessionId, Workspace};
use protocol::prompt::Prompt;
use protocol::worker::WorkerRequest;

use crate::hub::Hub;
use crate::hub::carrying_on::Cause;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, a_chat, a_turn, hub_with_stand_in_workers, the_agent_says};
use crate::worker_link::WorkerLink;

const QUICKLY: Duration = Duration::from_secs(2);

pub(super) fn log(hub: &Hub, chat: &SessionId) -> Vec<protocol::event::SessionEvent> {
    hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap()
}

/// How often the agent of `chat` was told `control`, by the stand-ins.
pub(super) fn told(asked: &Asked, chat: &SessionId, wanted: fn(&Control) -> bool) -> usize {
    asked
        .requests(|request| {
            let WorkerRequest::AgentControl(sent) = request else { return None };
            (sent.session_id == *chat && wanted(&sent.control)).then_some(())
        })
        .len()
}

fn is_cancel(control: &Control) -> bool {
    matches!(control, Control::Cancel)
}

pub(super) fn is_decision(control: &Control) -> bool {
    matches!(control, Control::Decide { .. })
}

/// A chat with its agent started and idle, whose workspace's worker then can't be reached, as one whose connection
/// dropped. Giving the link back, and clearing the workspace, is the worker being reached again.
pub(super) struct Cut {
    pub(super) hub: Arc<Hub>,
    pub(super) asked: Arc<Asked>,
    pub(super) workspace: Workspace,
    pub(super) chat: SessionId,
    pub(super) link: Arc<WorkerLink>,
}

impl Cut {
    pub(super) async fn new() -> (Self, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (workspace, chat) = a_chat(&hub).await;
        a_turn(&hub, &asked, &chat.id, Prompt::new("work"), None).await;
        let link = hub.workers.lock().get(&workspace.id).cloned().unwrap();
        (Self { hub, asked, workspace, chat: chat.id, link }, dir)
    }

    pub(super) fn cut(&self, link: Option<crate::worker_link::WorkerLinkId>) {
        self.hub.workers.lock().remove(&self.workspace.id);
        let (id, instance) = (&self.workspace.id, &self.workspace.instance_id);
        self.hub.disconnected.mark(id, instance, Cause::ConnectionDropped, true, link);
    }

    pub(super) fn reached_again(&self) {
        self.hub.workers.lock().insert(self.workspace.id.clone(), self.link.clone());
        self.hub.disconnected.clear(&self.workspace.id);
    }
}

#[tokio::test]
async fn a_stop_while_disconnected_is_answered_at_once_takes_back_what_waits_and_stops_the_agent_once_it_is_back() {
    let (cut, _dir) = Cut::new().await;
    let given_before = cut.asked.prompts_given(&cut.chat);
    cut.cut(None);
    let (waiting, _) = cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new("never"), None).await.unwrap();

    let stopped = tokio::time::timeout(QUICKLY, cut.hub.session_cancel(cut.chat.clone())).await;
    waiting::task::for_what_mustnt_happen(Duration::from_millis(300)).await;
    let told_meanwhile = told(&cut.asked, &cut.chat, is_cancel);
    cut.reached_again();
    waiting::task::until(TIMEOUT, "the agent to be told to stop", || told(&cut.asked, &cut.chat, is_cancel) == 1).await;

    assert!(stopped.is_ok_and(|stopped| stopped.is_ok()), "answered at once");
    assert_eq!(told_meanwhile, 0, "nothing could be told it");
    let dropped =
        |e: &protocol::event::SessionEvent| matches!(e.body, EventBody::PromptDropped { prompt } if prompt == waiting);
    assert!(log(&cut.hub, &cut.chat).iter().any(dropped), "what waited is taken back");
    assert_eq!(cut.asked.prompts_given(&cut.chat), given_before, "and never sent");
}

#[tokio::test]
async fn an_answer_to_an_approval_while_disconnected_is_recorded_and_reaches_the_agent_once_it_is_back() {
    let (cut, _dir) = Cut::new().await;
    let mut claims = Capabilities::default();
    claims.approvals.requests = Some(Requests { parts: Vec::new(), kept: Vec::new() });
    let asking = [protocol::fixtures::started_claiming(claims), approval_request("a", to_run("ls")).into()];
    the_agent_says(&cut.hub, &cut.asked, &cut.chat, asking).await;
    cut.cut(None);

    let answered =
        tokio::time::timeout(QUICKLY, cut.hub.session_decide(cut.chat.clone(), "a".into(), allow_once())).await;
    waiting::task::for_what_mustnt_happen(Duration::from_millis(300)).await;
    let told_meanwhile = told(&cut.asked, &cut.chat, is_decision);
    cut.reached_again();
    waiting::task::until(TIMEOUT, "the agent to be given the answer", || told(&cut.asked, &cut.chat, is_decision) == 1)
        .await;

    assert!(answered.is_ok_and(|answered| answered.is_ok()), "answered at once");
    assert_eq!(told_meanwhile, 0);
    let resolved = |e: &protocol::event::SessionEvent| matches!(e.body, EventBody::ApprovalResolved { .. });
    assert!(log(&cut.hub, &cut.chat).iter().any(resolved), "recorded as it's answered");
}

#[tokio::test]
async fn what_waited_for_an_agent_found_gone_goes_to_the_next_agent() {
    let (cut, _dir) = Cut::new().await;
    cut.cut(Some(cut.link.id));
    let (waiting, _) = cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new("for the next"), None).await.unwrap();
    let launches = cut.asked.launches(&cut.chat).len();

    // Found gone, and recovered: a worker is there for the next agent.
    cut.hub.tell_agents_lost(&cut.workspace.id).await;
    cut.reached_again();
    waiting::task::until(TIMEOUT, "the prompt to be given", || cut.asked.prompts_given(&cut.chat).contains(&waiting))
        .await;

    let dropped =
        |e: &protocol::event::SessionEvent| matches!(e.body, EventBody::PromptDropped { prompt } if prompt == waiting);
    assert!(!log(&cut.hub, &cut.chat).iter().any(dropped), "it was never given to the agent that's gone");
    assert_eq!(cut.asked.launches(&cut.chat).len(), launches + 1, "a new agent was started for it");
}

/// Stop holds the queue, since it's for the person to say whether to go on. Here the turn it was to stop ends meanwhile,
/// as it can while the worker can't be reached, so nothing cancelled it and nothing but the stop says the queue waits.
#[tokio::test]
async fn a_stop_kept_for_the_worker_holds_the_queue_though_the_turn_ends_by_itself_meanwhile() {
    use protocol::event::{AgentRunState, TurnOutcome};
    let (cut, _dir) = Cut::new().await;
    let (turn, _) = cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new("a long turn"), None).await.unwrap();
    waiting::task::until(TIMEOUT, "the turn's prompt to be given", || {
        cut.asked.prompts_given(&cut.chat).contains(&turn)
    })
    .await;
    the_agent_says(&cut.hub, &cut.asked, &cut.chat, [EventBody::PromptTaken { prompt: turn }]).await;
    cut.hub.session_queue(cut.chat.clone(), "q".into(), Prompt::new("after the turn"), None).await.unwrap();
    cut.cut(None);

    cut.hub.session_cancel(cut.chat.clone()).await.unwrap();
    let ends =
        [protocol::fixtures::turn_ended(TurnOutcome::Success), EventBody::AgentState { state: AgentRunState::Idle }];
    the_agent_says(&cut.hub, &cut.asked, &cut.chat, ends).await;
    cut.reached_again();
    waiting::task::until(TIMEOUT, "the agent to be told to stop", || told(&cut.asked, &cut.chat, is_cancel) == 1).await;
    waiting::task::for_what_mustnt_happen(Duration::from_millis(500)).await;

    let session = cut.hub.store.get_session(&cut.chat).unwrap().session;
    assert!(session.queue_held, "the queue holds after a stop");
    assert_eq!(cut.asked.prompts_given(&cut.chat).len(), 2, "so the queued prompt wasn't sent: {:?}", session.queued);
}
