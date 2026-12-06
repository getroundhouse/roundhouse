use protocol::event::{AgentRunState, EventBody, ExitReason, TurnOutcome};
use protocol::model::{RevisionNumber, SessionStatus};
use protocol::prompt::Prompt;

use super::*;
use protocol::prompt::PromptFrom;

fn prompt() -> EventBody {
    EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("x"), from: PromptFrom::Person }
}

fn idle() -> EventBody {
    EventBody::AgentState { state: AgentRunState::Idle }
}

pub(in super::super) fn ended(outcome: TurnOutcome) -> EventBody {
    EventBody::TurnEnded {
        outcome,
        result: None,
        errors: Vec::new(),
        duration_ms: None,
        cost_usd: None,
        num_turns: None,
        started_at_ms: None,
        models: Vec::new(),
        tokens: None,
        only_compacted: false,
        request_failed: false,
    }
}

fn ready(watch: &QueueWatch) -> bool {
    watch.ready(SessionStatus::Idle, false)
}

fn exited(reason: ExitReason) -> EventBody {
    EventBody::AgentExited { reason, code: None, signal: None, stderr_tail: vec![] }
}

#[test]
fn the_queue_waits_until_the_agent_has_taken_every_prompt_it_was_sent() {
    let mut watch = QueueWatch::default();
    watch.set_untaken(vec![Seq::new(1), Seq::new(2)]);
    assert!(!ready(&watch));

    watch.set_untaken(vec![Seq::new(2)]);
    assert!(!ready(&watch), "one still waiting");
    watch.set_untaken(Vec::new());
    assert!(ready(&watch));
    assert!(!watch.ready(SessionStatus::Running, false) && !watch.ready(SessionStatus::Idle, true));
}

#[test]
fn the_queue_waits_for_work_in_the_background_but_not_for_an_agent_that_went_away() {
    let watch = QueueWatch::default();

    assert!(!watch.ready(SessionStatus::Background, false), "the agent picks up again by itself once that finishes");
    assert!(watch.ready(SessionStatus::Interrupted, false), "a prompt resumes the conversation");
}

#[test]
fn an_idle_with_a_prompt_the_agent_has_yet_to_take_is_from_before_it() {
    let mut watch = QueueWatch::default();
    assert!(!watch.idle_is_stale());

    watch.set_untaken(vec![Seq::new(3)]);

    assert!(watch.idle_is_stale());
}

fn record(watch: &mut QueueWatch, body: &EventBody, from: SessionStatus, to: SessionStatus) {
    if let Some(held) = watch.held_after(body, from, to, false) {
        watch.hold(held);
    }
}

#[spec_link::spec(
    "proposals.md",
    "while-the-chat-s-queue-is-held-your-answer-waits-in-it-and-taking-it-out-of-the-queue-takes-the-answer-back"
)]
#[test]
fn a_stop_holds_the_queue_until_the_person_sends_a_prompt() {
    use SessionStatus::{Idle, Running};
    let mut watch = QueueWatch::default();
    record(&mut watch, &ended(TurnOutcome::Cancelled), Running, Idle);
    assert!(!ready(&watch));
    record(&mut watch, &idle(), Idle, Idle);
    assert_eq!(watch.held_after(&ended(TurnOutcome::Success), Running, Idle, false), None, "only a prompt lets it go");
    let compacting = EventBody::CompactionAsked { client_msg_id: None, keeping: None };
    assert_eq!(watch.held_after(&compacting, Idle, Running, false), None, "asking to compact isn't asking to go on");
    let from = PromptFrom::ProposalResponse { proposal: "p".into(), revision: RevisionNumber::FIRST };
    let answer = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("I chose B"), from };
    assert_eq!(watch.held_after(&answer, Idle, Running, false), None, "the hub's prompt isn't the person going on");

    record(&mut watch, &prompt(), Idle, Running);
    record(&mut watch, &EventBody::PromptTaken { prompt: Seq::new(3) }, Running, Running);
    record(&mut watch, &ended(TurnOutcome::Success), Running, Idle);
    assert!(ready(&watch));
}

/// The next prompt could fail as the turn did, as on a usage limit, so it's for the person to say whether to go on.
#[test]
fn a_turn_that_failed_holds_the_queue_until_the_person_sends_a_prompt() {
    use SessionStatus::{Idle, Running};
    let mut watch = QueueWatch::default();

    record(&mut watch, &ended(TurnOutcome::Error), Running, Idle);

    assert!(!ready(&watch));
    record(&mut watch, &prompt(), Idle, Running);
    record(&mut watch, &EventBody::PromptTaken { prompt: Seq::new(3) }, Running, Running);
    record(&mut watch, &ended(TurnOutcome::Success), Running, Idle);
    assert!(ready(&watch));
}

/// The hub couldn't give the agent the prompt, as when its files couldn't be put in the worktree, or its run refused
/// it, which the next prompt could fail as well.
#[test]
fn a_turn_whose_prompt_the_hub_couldnt_give_the_agent_holds_the_queue() {
    use SessionStatus::{Idle, Running};
    let mut watch = QueueWatch::default();
    let dropped = EventBody::PromptDropped { prompt: Seq::new(3) };
    assert_eq!(watch.held_after(&dropped, Running, Running, false), None, "a prompt that didn't start the turn");

    if let Some(held) = watch.held_after(&dropped, Running, Idle, true) {
        watch.hold(held);
    }

    assert!(!ready(&watch));
}

#[test]
fn an_agent_gone_mid_turn_holds_the_queue_and_once_let_go_its_sent_to_a_new_one() {
    use SessionStatus::{Interrupted, Running};
    let mut watch = QueueWatch::default();
    let exited = exited(ExitReason::Unexpected);
    record(&mut watch, &exited, Running, Interrupted);
    assert!(!watch.ready(Interrupted, false));
    assert_eq!(watch.held_after(&exited, Interrupted, Interrupted, false), None, "only going away holds it");

    watch.hold(false);
    assert!(watch.ready(Interrupted, false));
    assert!(!QueueWatch::starting(true).ready(Interrupted, false), "a hub that finds it held keeps it held");
}
