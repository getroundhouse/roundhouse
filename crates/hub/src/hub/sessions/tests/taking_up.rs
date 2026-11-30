//! What a hub that has restarted does with what its agent's worker says it holds of the agent's line: it hands over the
//! untaken prompts the worker doesn't hold, once each, and gives the agent the answers the log has to what it waits on.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

use protocol::capability::approvals::Requests;
use protocol::capability::asking::TypedAnswer;
use protocol::capability::{Capabilities, Claimed, Control};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::fixtures::{allow_once, approval_request, asking, question, to_run, turn_ended};
use protocol::model::Seq;
use protocol::prompt::Prompt;

use super::outbox::{Cut, is_decision, log, told};
use protocol::worker::{WorkerRequest, WorkerResponse};

use crate::hub::carrying_on::Cause;
use crate::hub::stand_in_workers::{TIMEOUT, answering_first, the_agent_says};

#[tokio::test]
async fn a_worker_that_holds_some_of_the_untaken_prompts_is_handed_only_the_rest_in_order() {
    let (cut, _dir) = Cut::new().await;
    let given = cut.asked.prompts_given(&cut.chat).len();
    cut.cut(None);
    let mut sent = Vec::new();
    for text in ["one", "two", "three"] {
        sent.push(cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new(text), None).await.unwrap().0);
    }
    let live = cut.hub.live_session(&cut.chat).await.unwrap();

    // The worker was handed the first before the hub went, and holds it.
    live.take_up_line(Some(vec![sent[0]]), None).await;
    cut.reached_again();
    waiting::task::until(TIMEOUT, "the rest to be handed over", || {
        cut.asked.prompts_given(&cut.chat).len() >= given + 2
    })
    .await;
    waiting::task::for_what_mustnt_happen(Duration::from_millis(300)).await;

    assert_eq!(cut.asked.prompts_given(&cut.chat)[given..], [sent[1], sent[2]], "once, and in order");
}

#[tokio::test]
async fn a_worker_that_says_nothing_of_what_it_holds_is_given_none_of_what_was_waiting() {
    let (cut, _dir) = Cut::new().await;
    cut.cut(None);
    let (waiting, _) = cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new("never"), None).await.unwrap();
    let live = cut.hub.live_session(&cut.chat).await.unwrap();

    live.take_up_line(None, None).await;
    cut.reached_again();
    waiting::task::for_what_mustnt_happen(Duration::from_millis(300)).await;

    let dropped =
        |e: &protocol::event::SessionEvent| matches!(e.body, EventBody::PromptDropped { prompt } if prompt == waiting);
    assert!(log(&cut.hub, &cut.chat).iter().any(dropped), "dropped, as one for a worker the hub can't reach is");
    assert!(!cut.asked.prompts_given(&cut.chat).contains(&waiting));
}

/// An agent asks, the person answers and the hub records it, and then the hub restarts, so the next one finds the answer in
/// the log and the agent still waiting.
async fn answered_then_restarted(secret: bool) -> (Cut, tempfile::TempDir) {
    let (cut, dir) = Cut::new().await;
    let mut claims = Capabilities::default();
    claims.approvals.requests = Some(Requests { parts: Vec::new(), kept: Vec::new() });
    claims.asking.questions = Some(Claimed {});
    let typed = if secret { TypedAnswer::Secret } else { TypedAnswer::Yes };
    let asks = asking(vec![protocol::capability::asking::Question { typed, ..question("Which?", &[], false) }]);
    let said = [protocol::fixtures::started_claiming(claims), approval_request("q", asks).into()];
    the_agent_says(&cut.hub, &cut.asked, &cut.chat, said).await;
    let answer = protocol::capability::approvals::Decision::Answer {
        answers: vec![protocol::capability::asking::QuestionAnswer {
            typed: Some("an answer".into()),
            picked: Vec::new(),
        }],
    };
    cut.hub.session_decide(cut.chat.clone(), "q".into(), answer).await.unwrap();
    (cut, dir)
}

#[tokio::test]
async fn an_answer_the_log_has_is_given_again_to_an_agent_that_still_waits_on_it() {
    let (cut, _dir) = answered_then_restarted(false).await;
    let given = told(&cut.asked, &cut.chat, is_decision);
    let live = cut.hub.live_session(&cut.chat).await.unwrap();

    live.take_up_line(Some(Vec::new()), Some(vec!["q".into()])).await;

    assert_eq!((given, told(&cut.asked, &cut.chat, is_decision)), (1, 2), "the answer went to the agent again");
}

/// What was typed in answer to a secret question isn't in the log, so it can't be given again. The question is asked
/// again, as the agent's own, so the chat doesn't show it answered while the agent waits, and says why.
#[tokio::test]
async fn an_answer_with_a_secret_in_it_is_asked_for_again_rather_than_left_as_answered() {
    let (cut, _dir) = answered_then_restarted(true).await;
    let given = told(&cut.asked, &cut.chat, is_decision);
    let live = cut.hub.live_session(&cut.chat).await.unwrap();

    live.take_up_line(Some(Vec::new()), Some(vec!["q".into()])).await;

    assert_eq!(told(&cut.asked, &cut.chat, is_decision), given, "nothing with a blank secret went to the agent");
    let events = log(&cut.hub, &cut.chat);
    let asked = events.iter().filter(|e| matches!(e.body, EventBody::ApprovalRequested { .. })).count();
    assert_eq!(asked, 2, "it's asked again: {events:#?}");
    assert!(events.iter().any(|e| matches!(e.body, EventBody::Notice { .. })), "and the chat says why");
    let open = cut.hub.store.open_approvals(&cut.chat).unwrap();
    assert_eq!(open, ["q".into()], "so the person can answer it");
}

/// A prompt the run refused mid-turn is kept by the hub for the turn's end, and the worker gave it back, so it holds
/// nothing of it. A connection that dropped and came back within the same hub takes the line up too, and mustn't hand the
/// kept prompt over a second time, or the turn's end sends it twice.
#[tokio::test]
async fn a_prompt_kept_for_the_turns_end_isnt_handed_over_again_by_taking_up_a_worker_that_dropped_and_came_back() {
    let (cut, _dir) = Cut::new().await;
    let sent: Arc<Mutex<Vec<Seq>>> = Arc::default();
    answering_first(&cut.hub, &cut.workspace.id, &cut.asked, move |request| {
        let WorkerRequest::AgentControl(asked) = request else { return None };
        let Control::Prompt { seq, .. } = asked.control else { return None };
        let mut sent = sent.lock();
        if sent.contains(&seq) {
            return None;
        }
        sent.push(seq);
        (sent.len() == 2).then_some(Ok(WorkerResponse::AfterTheTurn))
    });
    let (work, _) = cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new("work"), None).await.unwrap();
    waiting::task::until(TIMEOUT, "work to be given", || cut.asked.prompts_given(&cut.chat).ends_with(&[work])).await;
    the_agent_says(&cut.hub, &cut.asked, &cut.chat, [EventBody::PromptTaken { prompt: work }]).await;
    let (kept, _) = cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new("kept"), None).await.unwrap();
    waiting::task::until(TIMEOUT, "kept to be given", || cut.asked.prompts_given(&cut.chat).ends_with(&[work, kept]))
        .await;
    let given = cut.asked.prompts_given(&cut.chat).len();

    // The connection drops and comes back, and the worker holds nothing: the agent took one, and the run refused the other.
    cut.cut(None);
    let live = cut.hub.live_session(&cut.chat).await.unwrap();
    live.take_up_line(Some(Vec::new()), None).await;
    cut.reached_again();
    waiting::task::for_what_mustnt_happen(Duration::from_millis(300)).await;
    assert_eq!(cut.asked.prompts_given(&cut.chat).len(), given, "not handed over while its turn runs");

    let idle = EventBody::AgentState { state: AgentRunState::Idle };
    the_agent_says(&cut.hub, &cut.asked, &cut.chat, [turn_ended(TurnOutcome::Success), idle]).await;
    waiting::task::until(TIMEOUT, "it to go at the turn's end", || cut.asked.prompts_given(&cut.chat).len() > given)
        .await;
    waiting::task::for_what_mustnt_happen(Duration::from_millis(300)).await;

    let after = cut.asked.prompts_given(&cut.chat);
    assert_eq!(after[given..], [kept], "once: {after:?}");
}

/// What a stand-in worker does with the next prompt it's asked to give its agent, which it's then given as usual.
#[derive(Default)]
enum Next {
    #[default]
    Given,
    /// The run takes prompts only at a turn's end, and its turn runs.
    AfterTheTurn,
    /// The worker's connection ends with the prompt on its way: the workspace is disconnected, by a worker that says
    /// what it holds, before the call fails, which is the order a connection that ends leaves them in.
    ConnectionEnds,
}

/// A chat whose agent is idle on a stand-in worker that does with each prompt what the test last said. Its link is the
/// stand-in's, so reaching it again finds the agent on it.
async fn saying_what_becomes_of_the_next_prompt() -> (Cut, Arc<Mutex<Next>>, tempfile::TempDir) {
    let (mut cut, dir) = Cut::new().await;
    let next: Arc<Mutex<Next>> = Arc::default();
    let (hub, said) = (Arc::downgrade(&cut.hub), next.clone());
    let (id, instance) = (cut.workspace.id.clone(), cut.workspace.instance_id.clone());
    answering_first(&cut.hub, &cut.workspace.id, &cut.asked, move |request| {
        let WorkerRequest::AgentControl(asked) = request else { return None };
        let Control::Prompt { .. } = asked.control else { return None };
        match std::mem::take(&mut *said.lock()) {
            Next::Given => None,
            Next::AfterTheTurn => Some(Ok(WorkerResponse::AfterTheTurn)),
            Next::ConnectionEnds => {
                let hub = hub.upgrade()?;
                hub.workers.lock().remove(&id);
                hub.disconnected.mark(&id, &instance, Cause::ConnectionDropped, true, None);
                hub.disconnected.worker_reports(&id, Some(true));
                Some(Err(ApiError::new(ErrorCode::Worker, "the connection to the worker was lost")))
            }
        }
    });
    // A turn on the stand-in, so the agent is running on it, and idle.
    let first = given_and_taken(&cut, "first").await;
    the_agent_says(&cut.hub, &cut.asked, &cut.chat, [turn_ended(TurnOutcome::Success), idle()]).await;
    cut.link = cut.hub.workers.lock().get(&cut.workspace.id).cloned().unwrap();
    assert!(cut.asked.prompts_given(&cut.chat).ends_with(&[first]));
    (cut, next, dir)
}

/// Sends a prompt, which starts a turn once the agent says it took it.
async fn given_and_taken(cut: &Cut, text: &str) -> Seq {
    let (sent, _) = cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new(text), None).await.unwrap();
    waiting::task::until(TIMEOUT, "the prompt to be given", || cut.asked.prompts_given(&cut.chat).ends_with(&[sent]))
        .await;
    the_agent_says(&cut.hub, &cut.asked, &cut.chat, [EventBody::PromptTaken { prompt: sent }]).await;
    sent
}

/// Waits for the agent to have been asked to take `times` prompts, and no more, and says whether `prompt` is recorded
/// as dropped.
async fn dropped_once_given(cut: &Cut, times: usize, prompt: Seq) -> bool {
    waiting::task::until(TIMEOUT, "the prompt to go", || cut.asked.prompts_given(&cut.chat).len() >= times).await;
    waiting::task::for_what_mustnt_happen(Duration::from_millis(300)).await;
    assert_eq!(cut.asked.prompts_given(&cut.chat).len(), times, "{:?}", cut.asked.prompts_given(&cut.chat));
    log(&cut.hub, &cut.chat)
        .iter()
        .any(|e| matches!(e.body, EventBody::PromptDropped { prompt: dropped } if dropped == prompt))
}

/// A connection that ends as a prompt is on its way fails the call, and says nothing of whether the agent has the
/// prompt. Only its worker can say, so nothing is recorded as dropped, and once the worker is back the prompt is handed
/// over again only if the worker doesn't hold it.
#[tokio::test]
async fn a_prompt_on_its_way_as_the_connection_drops_is_left_for_the_worker_to_say_whether_its_agent_has_it() {
    for (worker_holds_it, handed_again) in [(false, 1), (true, 0)] {
        let (cut, next, _dir) = saying_what_becomes_of_the_next_prompt().await;
        let given = cut.asked.prompts_given(&cut.chat).len();
        *next.lock() = Next::ConnectionEnds;

        let (sent, _) = cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new("on its way"), None).await.unwrap();
        let dropped_at_once = dropped_once_given(&cut, given + 1, sent).await;
        let live = cut.hub.live_session(&cut.chat).await.unwrap();
        live.take_up_line(Some(if worker_holds_it { vec![sent] } else { Vec::new() }), None).await;
        cut.reached_again();
        let dropped_since = dropped_once_given(&cut, given + 1 + handed_again, sent).await;

        assert!(!dropped_at_once, "the agent may have it, worker holds it: {worker_holds_it}");
        assert!(!dropped_since, "and it's never recorded as dropped, worker holds it: {worker_holds_it}");
    }
}

/// The same for a prompt the hub kept for the turn's end, which is on its way once the turn has ended. What was kept
/// behind it follows it once the line is taken up, since no turn's end is left to send it.
#[tokio::test]
async fn a_prompt_kept_for_the_turns_end_and_on_its_way_as_the_connection_drops_is_left_for_the_worker_too() {
    let (cut, next, _dir) = saying_what_becomes_of_the_next_prompt().await;
    given_and_taken(&cut, "work").await;
    *next.lock() = Next::AfterTheTurn;
    let (kept, _) = cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new("kept"), None).await.unwrap();
    let (behind, _) = cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new("behind"), None).await.unwrap();
    let live = cut.hub.live_session(&cut.chat).await.unwrap();
    live.delivered().await;
    let given = cut.asked.prompts_given(&cut.chat).len();
    *next.lock() = Next::ConnectionEnds;

    the_agent_says(&cut.hub, &cut.asked, &cut.chat, [turn_ended(TurnOutcome::Success), idle()]).await;
    let dropped_at_once = dropped_once_given(&cut, given + 1, kept).await;
    live.take_up_line(Some(Vec::new()), None).await;
    cut.reached_again();
    let dropped_since = dropped_once_given(&cut, given + 3, kept).await;

    assert!(!dropped_at_once && !dropped_since, "the agent may have it");
    assert_eq!(cut.asked.prompts_given(&cut.chat)[given..], [kept, kept, behind], "in the order they were sent");
    assert!(!dropped_once_given(&cut, given + 3, behind).await, "and what was behind it isn't dropped either");
}

fn idle() -> EventBody {
    EventBody::AgentState { state: AgentRunState::Idle }
}

/// The hub answers a prompt once it's recorded, and that it wasn't sent, for a worker that can't be sent one to keep,
/// goes in the log a moment after. The agent is never given it, and what a worker that dropped before said of itself
/// doesn't matter: the entry says what the worker that dropped last said.
#[tokio::test]
async fn a_prompt_for_a_worker_that_says_nothing_of_what_it_holds_is_recorded_as_dropped_whichever_dropped_before_it() {
    let (cut, _dir) = Cut::new().await;
    let given = cut.asked.prompts_given(&cut.chat).len();
    cut.cut(None);
    // A worker that did say, which dropped first, and was replaced by one that doesn't, which dropped too.
    cut.hub.disconnected.worker_reports(&cut.workspace.id, Some(true));
    cut.hub.disconnected.worker_reports(&cut.workspace.id, Some(false));

    let (sent, _) = cut.hub.session_prompt(cut.chat.clone(), None, Prompt::new("never"), None).await.unwrap();

    let dropped =
        |e: &protocol::event::SessionEvent| matches!(e.body, EventBody::PromptDropped { prompt } if prompt == sent);
    waiting::task::until(TIMEOUT, "the prompt to be recorded as dropped", || {
        log(&cut.hub, &cut.chat).iter().any(dropped)
    })
    .await;
    cut.reached_again();
    waiting::task::for_what_mustnt_happen(Duration::from_millis(300)).await;
    assert_eq!(cut.asked.prompts_given(&cut.chat).len(), given, "never given to the agent");
}

/// The question asked again is the agent's own to the person, who answers it as they did the first time: the hub takes the
/// answer, the log holds a second resolution of the same approval without the secret, and the agent is given it, with the
/// secret, once.
#[tokio::test]
async fn a_secret_question_asked_again_after_a_restart_can_be_answered_and_the_agent_gets_the_answer_once() {
    let (cut, _dir) = answered_then_restarted(true).await;
    let live = cut.hub.live_session(&cut.chat).await.unwrap();
    live.take_up_line(Some(Vec::new()), Some(vec!["q".into()])).await;
    let typed_to_agent = || {
        cut.asked.requests(|request| {
            let WorkerRequest::AgentControl(sent) = request else { return None };
            let Control::Decide { decision: protocol::capability::approvals::Decision::Answer { answers }, .. } =
                &sent.control
            else {
                return None;
            };
            (sent.session_id == cut.chat).then(|| answers[0].typed.clone())
        })
    };
    assert_eq!(typed_to_agent(), [Some("an answer".to_string())], "the first answer, before the restart");

    let again = protocol::capability::approvals::Decision::Answer {
        answers: vec![protocol::capability::asking::QuestionAnswer {
            typed: Some("the answer again".into()),
            picked: Vec::new(),
        }],
    };
    cut.hub.session_decide(cut.chat.clone(), "q".into(), again).await.unwrap();
    waiting::task::for_what_mustnt_happen(Duration::from_millis(300)).await;

    let typed = typed_to_agent();
    assert_eq!(typed, [Some("an answer".to_string()), Some("the answer again".to_string())], "once, with the secret");
    let events = log(&cut.hub, &cut.chat);
    let resolved = events.iter().filter(|e| matches!(e.body, EventBody::ApprovalResolved { .. })).count();
    assert_eq!(resolved, 2, "answered a second time: {events:#?}");
    let secret_kept = format!("{events:?}").contains("the answer again");
    assert!(!secret_kept, "and the log doesn't hold the secret");
    assert!(cut.hub.store.open_approvals(&cut.chat).unwrap().is_empty(), "so nothing's open");
}

/// An answer kept for a worker the hub can't reach is lost if the hub restarts before the worker is back, and a worker
/// that says nothing of what it holds can't be asked afterwards whether the agent still waits. So such an answer is
/// refused, and the approval stays open for when the worker can be reached.
#[tokio::test]
async fn an_answer_for_a_worker_that_says_nothing_of_what_it_holds_is_refused_and_the_approval_stays_open() {
    let (cut, _dir) = Cut::new().await;
    let mut claims = Capabilities::default();
    claims.approvals.requests = Some(Requests { parts: Vec::new(), kept: Vec::new() });
    let said = [protocol::fixtures::started_claiming(claims), approval_request("q", to_run("ls")).into()];
    the_agent_says(&cut.hub, &cut.asked, &cut.chat, said).await;
    let given = told(&cut.asked, &cut.chat, is_decision);
    cut.cut(None);
    cut.hub.disconnected.worker_reports(&cut.workspace.id, Some(false));

    let refused = cut.hub.session_decide(cut.chat.clone(), "q".into(), allow_once()).await.unwrap_err();

    assert_eq!(refused.code, protocol::client::ErrorCode::Conflict, "{refused:?}");
    assert_eq!(cut.hub.store.open_approvals(&cut.chat).unwrap(), ["q".into()], "still open");
    let resolved = |e: &protocol::event::SessionEvent| matches!(e.body, EventBody::ApprovalResolved { .. });
    assert!(!log(&cut.hub, &cut.chat).iter().any(resolved), "and nothing says it was answered");
    cut.reached_again();
    waiting::task::for_what_mustnt_happen(Duration::from_millis(300)).await;
    assert_eq!(told(&cut.asked, &cut.chat, is_decision), given, "the agent was given no answer");
}
