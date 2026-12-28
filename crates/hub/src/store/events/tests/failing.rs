//! Whether the agent's request failed again as it last did, going by the log alone.

use protocol::capability::turns::OwnTurn;
use protocol::event::{
    Again, AgentRunState, ContentBlock, EventBody, ExitReason, FailureKind, TaskChange, TaskOutcome, TurnOutcome,
};
use protocol::fixtures::events::user_prompt;
use protocol::fixtures::{conversation_opened, request_failed, turn_ended};
use protocol::model::{Seq, SessionId};

use super::super::super::tests::store_with_session;
use super::super::again_on;
use super::earlier::refused;

fn says(text: &str, subagent: Option<&str>) -> EventBody {
    let blocks = vec![ContentBlock::text(text)];
    let subagent = subagent.map(Into::into);
    EventBody::Assistant { message_id: None, subagent, model: None, blocks, first_index: None }
}

/// What Claude's CLI sends between two failed requests as one of its tasks ends and it picks up by itself.
fn picks_up_by_itself() -> Vec<EventBody> {
    let other = |kind: &str| EventBody::AgentOther { kind: kind.into(), subagent: None };
    vec![
        says("Here's the review.", Some("toolu_1")),
        EventBody::SubagentContext { subagent: "toolu_1".into(), tokens: 9 },
        EventBody::TaskChanged { task: "t1".into(), change: TaskChange::Updated, call: None, outcome: None },
        EventBody::SubagentEnded {
            subagent: "toolu_1".into(),
            outcome: TaskOutcome::Finished,
            report: None,
            context_tokens: None,
        },
        EventBody::AgentTasks { tasks: Vec::new(), stopped: Vec::new() },
        EventBody::AgentState { state: AgentRunState::Running },
        conversation_opened("thread".into()),
        other("system/status"),
        EventBody::OwnTurn(OwnTurn::TaskEnded { ended: Vec::new() }),
        EventBody::AgentLimits { limits: Vec::new() },
    ]
}

/// Each failure the agent reported, by its place in the log.
fn agains(bodies: Vec<EventBody>) -> Vec<(u64, Option<Again>)> {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let chat = SessionId::from("s");
    let mut said = Vec::new();
    for (mut body, seq) in bodies.into_iter().zip(1u64..) {
        if let EventBody::RequestFailed { subagent: None, failure, again, .. } = &mut body {
            *again = store.transaction(|tx| again_on(tx, &chat, failure)).unwrap();
            said.push((seq, *again));
        }
        store.append(&chat, None, &body).unwrap();
    }
    said
}

fn repeats(previous: u64, times: u32) -> Again {
    Again { previous: Seq::new(previous), times }
}

/// The repeat says how many times the failure has come in a row.
#[test]
fn the_same_failure_after_turns_that_came_to_nothing_else_repeats_the_one_before() {
    let mut bodies = vec![request_failed("limit", None), refused()];
    bodies.extend(picks_up_by_itself());
    let second = u64::try_from(bodies.len()).unwrap() + 1;
    bodies.extend([request_failed("limit", None), refused()]);
    bodies.extend(picks_up_by_itself());
    bodies.push(turn_ended(TurnOutcome::Success));
    let third = u64::try_from(bodies.len()).unwrap() + 1;
    bodies.push(request_failed("limit", None));

    assert_eq!(agains(bodies), [(1, None), (second, Some(repeats(1, 2))), (third, Some(repeats(second, 3)))]);
}

#[test]
fn anything_the_person_or_the_agent_does_between_two_failures_ends_the_row() {
    let exited =
        EventBody::AgentExited { reason: ExitReason::Unexpected, code: None, signal: None, stderr_tail: Vec::new() };
    let cancelled = turn_ended(TurnOutcome::Cancelled);
    for between in [user_prompt("Continue"), says("Picking up where I left off.", None), cancelled, exited] {
        let kind = between.kind();
        let bodies = vec![request_failed("limit", None), between, request_failed("limit", None)];
        assert_eq!(agains(bodies), [(1, None), (3, None)], "{kind}");
    }
}

/// One that differs only in when its limit resets, or only in its kind, starts another. A subagent's failure is in its
/// own tab, so it's no part of the agent's row.
#[test]
fn another_failure_starts_a_row_and_a_subagents_is_no_part_of_one() {
    let mut resets_later = request_failed("limit", None);
    if let EventBody::RequestFailed { failure, .. } = &mut resets_later {
        failure.resets_at_ms = Some(9_000);
    }
    let mut overloaded = request_failed("limit", None);
    if let EventBody::RequestFailed { failure, .. } = &mut overloaded {
        failure.kind = FailureKind::Overloaded;
    }
    let of_a_subagent = request_failed("limit", Some("toolu_1"));
    let bodies =
        vec![resets_later, request_failed("limit", None), of_a_subagent, request_failed("limit", None), overloaded];

    assert_eq!(agains(bodies), [(1, None), (2, None), (4, Some(repeats(2, 2))), (5, None)]);
}
