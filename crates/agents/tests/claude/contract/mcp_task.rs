//! `../../fixtures/claude_mcp_task.jsonl` has a call to a tool answered with an MCP task, as the worker's
//! `wait_for_pull_request` is. `claude_mcp_task_resumed.jsonl` resumes the same conversation after SIGTERM, and the
//! server calls off a third task.

use agents::claude::{Normalizer, Parsed};
use protocol::capability::turns::OwnTurn;
use protocol::event::{ContentBlock, EventBody, TaskChange, TaskKind, TaskOutcome};

const STOPPED: &str = include_str!("../../fixtures/claude_mcp_task.jsonl");
const RESUMED: &str = include_str!("../../fixtures/claude_mcp_task_resumed.jsonl");

fn events(lines: &str) -> Vec<EventBody> {
    let mut normalizer = Normalizer::default();
    lines
        .lines()
        .filter_map(|line| match normalizer.line(line).parsed {
            Parsed::Event(body) | Parsed::EventWithImages { body, .. } => Some(body),
            _ => None,
        })
        .collect()
}

#[derive(Debug, PartialEq)]
enum Step {
    Listed(Vec<TaskKind>),
    Ended,
}

fn steps(events: &[EventBody]) -> Vec<Step> {
    events
        .iter()
        .filter_map(|event| match event {
            EventBody::AgentTasks { tasks, .. } => Some(Step::Listed(tasks.iter().map(|task| task.kind).collect())),
            EventBody::TurnEnded { .. } => Some(Step::Ended),
            _ => None,
        })
        .collect()
}

#[test]
fn a_task_the_wait_tool_answered_with_is_a_wait_and_its_end_starts_a_turn() {
    let steps = steps(&events(STOPPED));

    let waiting = Step::Listed(vec![TaskKind::Wait]);
    assert_eq!(
        steps,
        [waiting, Step::Ended, Step::Listed(vec![]), Step::Ended, Step::Listed(vec![TaskKind::Wait]), Step::Ended]
    );
}

/// It does so even though the call that started the task was the stopped process's.
#[test]
fn a_resumed_cli_lists_its_wait_again_first_and_takes_a_turn_once_it_ends() {
    let events = events(RESUMED);

    assert!(matches!(&events[0], EventBody::AgentTasks { .. }), "first: {:?}", events[0]);
    let steps = steps(&events);
    assert_eq!(steps[..3], [Step::Listed(vec![TaskKind::Wait]), Step::Listed(vec![]), Step::Ended]);
}

/// It leaves the list as one that failed, not one that was stopped.
#[test]
fn a_wait_the_server_calls_off_leaves_the_list_and_starts_a_turn() {
    let events = events(RESUMED);

    let steps = steps(&events);
    assert_eq!(steps[3..], [Step::Listed(vec![TaskKind::Wait]), Step::Ended, Step::Listed(vec![]), Step::Ended]);
    let stopped = |event: &EventBody| matches!(event, EventBody::AgentTasks { stopped, .. } if !stopped.is_empty());
    assert!(!events.iter().any(stopped), "none was stopped");
}

/// `None` for a turn the CLI didn't take by itself.
pub(in super::super) fn own_turns(lines: &str) -> Vec<Option<Vec<(String, TaskKind, TaskOutcome)>>> {
    let mut normalizer = Normalizer::default();
    let mut turns = Vec::new();
    for line in lines.lines() {
        let read = normalizer.line(line);
        if let Parsed::Event(EventBody::AgentInit { .. }) = read.parsed {
            let named = match read.after {
                Some(EventBody::OwnTurn(OwnTurn::TaskEnded { ended })) => Some(
                    ended
                        .into_iter()
                        .map(|ended| (ended.task.id.to_string(), ended.task.kind, ended.outcome))
                        .collect(),
                ),
                _ => None,
            };
            turns.push(named);
        }
    }
    turns
}

#[test]
fn each_turn_the_cli_takes_by_itself_names_the_wait_that_started_it() {
    let wait = |id: &str, outcome| Some(vec![(id.to_string(), TaskKind::Wait, outcome)]);

    assert_eq!(own_turns(STOPPED), [None, wait("krcm4d0sb", TaskOutcome::Finished), None]);
    let called_off = wait("kztvhoebo", TaskOutcome::Failed);
    assert_eq!(own_turns(RESUMED), [wait("kp98x6sln", TaskOutcome::Finished), None, called_off]);
}

#[test]
fn a_resumed_wait_names_the_call_that_already_returned_in_the_first_process() {
    let first = events(STOPPED);
    let resumed = events(RESUMED);
    let call = resumed
        .iter()
        .find_map(|body| {
            let EventBody::TaskChanged { task, change: TaskChange::Ended, call, outcome: Some(TaskOutcome::Finished) } =
                body
            else {
                return None;
            };
            assert_eq!(task.as_str(), "kp98x6sln");
            call.as_ref()
        })
        .unwrap();
    let mut pair = Vec::new();
    for (process, body) in first.iter().map(|b| (1, b)).chain(resumed.iter().map(|b| (2, b))) {
        if let EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } = body {
            for block in blocks {
                if matches!(block, ContentBlock::Call { id, .. } if id == call) {
                    pair.push((process, "call"));
                }
                if matches!(block, ContentBlock::CallResult { tool_use_id, .. } if tool_use_id == call) {
                    pair.push((process, "return"));
                }
            }
        }
    }
    assert_eq!(pair, [(1, "call"), (1, "return")]);
}
