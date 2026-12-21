//! `../fixtures/claude_background.jsonl` was captured by `tools/smoke/capture_claude_fixture.py --background`: a
//! command that finished after its turn had ended, the turn the agent started by itself to take that in, then another
//! command, still running when SIGTERM stopped the CLI. Rerun it after a CLI upgrade.

#![cfg(test)]

use agents::claude::{Normalizer, Parsed};
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::Ended;
use protocol::event::{AgentRunState, ContentBlock, EventBody, TaskChange, TaskKind, TaskOutcome};

const BACKGROUND: &str = include_str!("../fixtures/claude_background.jsonl");

fn events() -> Vec<EventBody> {
    let mut normalizer = Normalizer::default();
    BACKGROUND
        .lines()
        .filter_map(|line| match normalizer.line(line).parsed {
            Parsed::Event(body) | Parsed::EventWithImages { body, .. } => Some(body),
            _ => None,
        })
        .collect()
}

fn next_word_on_the_agent(events: &[EventBody], at: usize) -> Option<&EventBody> {
    events[at + 1..].iter().find(|body| {
        matches!(body, EventBody::AgentState { .. } | EventBody::AgentInit { .. } | EventBody::TurnEnded { .. })
    })
}

/// Each with whether a turn had ended before it, since the last started.
fn emptied(events: &[EventBody]) -> Vec<(usize, &EventBody, bool)> {
    let mut between_turns = false;
    let mut found = Vec::new();
    for (at, body) in events.iter().enumerate() {
        match body {
            EventBody::TurnEnded { .. } => between_turns = true,
            EventBody::AgentInit { .. } | EventBody::AgentState { state: AgentRunState::Running } => {
                between_turns = false;
            }
            EventBody::AgentTasks { tasks, .. } if tasks.is_empty() => found.push((at, body, between_turns)),
            _ => {}
        }
    }
    found
}

#[test]
fn once_its_work_finishes_between_turns_the_agent_says_next_that_its_running_again() {
    let events = events();
    let (at, list, between_turns) = emptied(&events)[0];

    assert!(between_turns, "the command finished during a turn");
    assert!(matches!(list, EventBody::AgentTasks { stopped, .. } if stopped.is_empty()), "{list:?}");
    let next = next_word_on_the_agent(&events, at);
    assert!(matches!(next, Some(EventBody::AgentState { state: AgentRunState::Running })), "{next:?}");
}

/// The CLI exits next, which the capture doesn't hold.
#[test]
fn sigterm_stops_the_agents_work_and_says_so_before_it_exits() {
    let events = events();
    let &(at, list, between_turns) = emptied(&events).last().unwrap();

    assert!(between_turns);
    assert!(matches!(list, EventBody::AgentTasks { stopped, .. } if stopped.len() == 1), "{list:?}");
    assert_eq!(next_word_on_the_agent(&events, at), None, "it said more before it exited");
}

#[test]
fn every_line_is_understood_or_deliberately_kept() {
    let mut normalizer = Normalizer::default();
    for (i, line) in BACKGROUND.lines().enumerate() {
        if let Parsed::Event(EventBody::AgentOther { kind, .. }) = normalizer.line(line).parsed {
            let needs_handling = ["unparsed", "assistant", "user", "result", "stream_event"];
            assert!(!needs_handling.contains(&kind.as_str()), "line {i}: {kind}");
        }
    }
}

#[test]
fn the_turn_the_cli_takes_by_itself_names_the_command_that_started_it() {
    let turns = super::contract::own_turns(BACKGROUND);

    let finished = Some(vec![("byixe0hg3".to_string(), TaskKind::Command, TaskOutcome::Finished)]);
    assert_eq!(turns[..2], [None, finished]);
}

#[test]
fn each_command_returns_once_with_the_task_that_later_finishes_or_stops() {
    let log = events();
    let mut returns = Vec::new();
    let mut endings = Vec::new();
    for body in &log {
        if let EventBody::AgentUser { blocks, .. } = body {
            for block in blocks {
                if let ContentBlock::CallResult { tool_use_id, output: CallOutput::Command(command), .. } = block {
                    let Ended::Backgrounded { task } = &command.ended else { panic!("{command:?}") };
                    assert_eq!(command.exit_code, None);
                    assert!(command.output.contains(task.as_str()));
                    returns.push((tool_use_id, task));
                }
            }
        }
        if let EventBody::TaskChanged { task, change: TaskChange::Ended, call: Some(call), outcome: Some(outcome) } =
            body
        {
            assert_eq!(returns.last(), Some(&(call, task)));
            endings.push(*outcome);
        }
    }
    assert_eq!(returns.len(), 2);
    assert_eq!(endings, [TaskOutcome::Finished, TaskOutcome::Stopped]);
}
