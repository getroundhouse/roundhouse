//! What a hub that has restarted does with what its agent's worker says it holds of the agent's line: it hands over the
//! untaken prompts the worker doesn't hold, once each, and gives the agent the answers the log has to what it waits on.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

use protocol::capability::approvals::Requests;
use protocol::capability::asking::TypedAnswer;
use protocol::capability::{Capabilities, Claimed, Control};
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::fixtures::{allow_once, approval_request, asking, question, to_run, turn_ended};
use protocol::model::Seq;
use protocol::prompt::Prompt;

use super::outbox::{Cut, is_decision, log, told};
use protocol::worker::{WorkerRequest, WorkerResponse};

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
