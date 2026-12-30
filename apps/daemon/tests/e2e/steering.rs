#![cfg(test)]

use protocol::client::chat_controls::ChatStatus;
use protocol::event::{ChatEvent, EventBody, TurnOutcome};
use protocol::model::Seq;

use crate::support::calls::wait_for_tool;
use crate::support::{Gate, TestDaemon, assistant_text, wait_for_status};

fn position(events: &[ChatEvent], wanted: impl Fn(&EventBody) -> bool) -> Option<Seq> {
    events.iter().find(|e| wanted(&e.body)).map(|e| e.seq)
}

#[test]
fn a_prompt_sent_mid_turn_joins_that_turn_once_the_running_tool_has_finished() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let tool = Gate::new(&daemon, "tool");
    let first = client.chat_prompt(&chat.id, &format!("hang-until:{tool}"), None).unwrap();
    wait_for_tool(&daemon, &chat.id);

    let steered = client.chat_prompt(&chat.id, "say:steered", None).unwrap();
    tool.wait_for_a_prompt();
    let meanwhile = daemon.events(&chat.id);
    tool.open();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 1);

    let taken =
        |prompt: Seq| move |body: &EventBody| matches!(body, EventBody::PromptTaken { prompt: p } if *p == prompt);
    assert!(position(&meanwhile, taken(first)).is_some(), "the first prompt was taken as its turn began");
    assert!(position(&meanwhile, taken(steered)).is_none(), "not while the tool runs");
    let finished = position(&events, |b| matches!(b, EventBody::AgentUser { .. })).unwrap();
    let taken_at = position(&events, taken(steered)).expect("taken in the end");
    assert!(taken_at > finished, "after the tool's result");
    assert!(assistant_text(&events).ends_with("steered"));
    let ended = events.iter().filter(|e| matches!(e.body, EventBody::TurnEnded { .. })).count();
    assert_eq!(ended, 1, "both prompts share the turn's result");
}

#[test]
fn stopping_drops_a_prompt_before_handoff() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace_planning(&client);
    client.chat_prompt(&chat.id, "tool:echo x", None).unwrap();
    // The approval request alone can arrive before the hub learns the agent cannot take input.
    wait_for_status(&client, &chat.id, &ChatStatus::WaitingApproval);
    let steered = client.chat_prompt(&chat.id, "say:never", None).unwrap();

    client.chat_cancel(&chat.id).unwrap();
    wait_for_status(&client, &chat.id, &ChatStatus::Stopped);

    let events = daemon.events(&chat.id);
    assert!(events.iter().any(|e| matches!(e.body, EventBody::TurnEnded { outcome: TurnOutcome::Cancelled, .. })));
    assert_eq!(outcomes(&events, steered), [&EventBody::PromptDropped { prompt: steered }]);
    assert!(!assistant_text(&events).contains("never"));
}

#[test]
fn a_prompt_the_agent_had_read_but_not_taken_when_it_died_is_unconfirmed() {
    for withdrawn in [false, true] {
        let daemon = TestDaemon::start();
        let client = daemon.client();
        let (_, chat) = daemon.workspace(&client);
        let tool = Gate::new(&daemon, "tool");
        client.chat_prompt(&chat.id, &format!("hang-until:{tool}; crash:3"), None).unwrap();
        wait_for_tool(&daemon, &chat.id);
        let steered = client.chat_prompt(&chat.id, "say:never", None).unwrap();
        tool.wait_for_a_prompt();

        if withdrawn {
            client.chat_cancel(&chat.id).unwrap();
        }
        // Exit without answering the steer. The worker tests advance a paused clock to force the exit.
        tool.open();
        let status = if withdrawn { ChatStatus::Stopped } else { ChatStatus::Failed };
        wait_for_status(&client, &chat.id, &status);

        let events = daemon.events(&chat.id);
        assert!(events.iter().any(|e| matches!(e.body, EventBody::AgentExited { .. })));
        assert!(!events.iter().any(|e| matches!(e.body, EventBody::TurnEnded { .. })));
        let unconfirmed = EventBody::PromptUnconfirmed { prompt: steered, withdrawn };
        assert_eq!(outcomes(&events, steered), [&unconfirmed]);

        client.chat_prompt(&chat.id, "say:after", None).unwrap();
        let events = daemon.wait_for_turn_end(&client, &chat.id, 1);
        assert_eq!(outcomes(&events, steered), [&unconfirmed]);
        assert_eq!(assistant_text(&events), "after");
        let read = std::fs::read_to_string(daemon.agent_state().join("read-prompts")).unwrap();
        assert_eq!(read.lines().filter(|line| *line == "say:never").count(), 1, "{read}");
    }
}

fn outcomes(events: &[ChatEvent], of: Seq) -> Vec<&EventBody> {
    events
        .iter()
        .filter_map(|e| match e.body {
            EventBody::PromptTaken { prompt }
            | EventBody::PromptDropped { prompt }
            | EventBody::PromptUnconfirmed { prompt, .. } => (prompt == of).then_some(&e.body),
            _ => None,
        })
        .collect()
}
