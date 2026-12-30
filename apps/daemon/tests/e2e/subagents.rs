#![cfg(test)]

use client_core::{TranscriptReader, View};
use protocol::capability::calls::Call;
use protocol::client::window::{Filter, INITIAL_ITEMS, Window};
use protocol::event::{AgentRunState, ChatEvent, ContentBlock, EventBody, TaskOutcome};
use protocol::model::{ChatId, Place, SubagentId, ToolUseId};

use crate::support::{Gate, TestDaemon, wait_until, writing};

fn subagent_call(daemon: &TestDaemon, chat_id: &ChatId) -> ToolUseId {
    let mut call = None;
    wait_until("the subagent's call", || {
        call = daemon.events(chat_id).iter().find_map(|event| match &event.body {
            EventBody::Assistant { blocks, .. } => blocks.iter().find_map(|block| match block {
                ContentBlock::Call { id, call: Call::Subagent(_) } => Some(id.clone()),
                _ => None,
            }),
            _ => None,
        });
        call.is_some()
    });
    call.unwrap()
}

/// The CLI names the subagent by the task it runs as, which isn't the call.
fn subagent(daemon: &TestDaemon, chat_id: &ChatId) -> (ToolUseId, SubagentId) {
    let call = subagent_call(daemon, chat_id);
    let mut id = None;
    wait_until("the subagent's start", || {
        id = daemon.events(chat_id).iter().find_map(|event| match &event.body {
            EventBody::SubagentStarted { call: started, .. } if *started == call => event.body.subagent_started(),
            _ => None,
        });
        id.is_some()
    });
    let id = id.unwrap();
    assert_ne!(id, SubagentId::of_call(&call), "a test of a subagent named by its call can't tell the two apart");
    (call, id)
}

fn assert_placed(events: &[ChatEvent], subagent: Option<&SubagentId>) {
    for (place, event) in (1..).zip(events) {
        assert_eq!((event.subagent.as_ref(), event.place), (subagent, Place::new(place)), "{event:?}");
    }
}

fn check_window(open: &TranscriptReader, events: &[ChatEvent]) {
    let last = events.last().unwrap();
    let doc = open.document();
    let all = Window::Latest { filter: Filter::Diagnostics, count: INITIAL_ITEMS };
    open.move_window(all);
    wait_until("all saved events with diagnostics", || {
        open.read(|log| log.complete() && log.window() == Some(all) && log.through() >= last.seq)
    });
    open.read(|log| {
        assert!(!log.earlier() && !log.later());
        assert!(log.tail().is_empty());
        for event in events {
            if matches!(event.body, EventBody::PromptTaken { .. }) {
                continue;
            }
            let item = log.item_of(event.seq).unwrap_or_else(|| panic!("missing {event:?}"));
            let shown = item.event(&doc);
            assert_eq!(item.place, event.place);
            assert_eq!(log.row_of(event.seq), log.item_row(item.order.id));
            assert_eq!(shown.body.kind(), event.body.kind());
            if matches!(event.body, EventBody::SubagentStarted { .. } | EventBody::SubagentEnded { .. }) {
                assert_eq!(shown.body, event.body);
            }
            if let EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } = &event.body {
                assert_eq!(item.block(), blocks.first());
            }
        }
        assert!(log.loaded_items().iter().all(|item| events.iter().any(|e| e.seq == item.order.id.seq)));
    });
}

#[test]
fn the_agents_own_events_and_a_subagents_are_read_and_followed_apart() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let report = Gate::new(&daemon, "report");
    client.chat_prompt(&chat.id, &format!("agent-until:{report}:Look around"), None).unwrap();
    let (call, id) = subagent(&daemon, &chat.id);
    let hub = daemon.hub();
    let own = hub.hub().open_transcript(&chat.id, View::Own);
    let work = hub.hub().open_transcript(&chat.id, View::Subagent(id.clone()));
    wait_until("the subagent to write", || {
        writing(&work).contains("There's") && own.read(client_core::transcript_log::TranscriptLog::complete)
    });
    assert!(!writing(&own).contains("There's"));
    report.open();

    // TurnEnded makes the chat idle before the fake agent reports Idle in a separate event.
    daemon.wait_for_turn_end(&client, &chat.id, 1);
    let mut events = Vec::new();
    wait_until("the agent's idle event", || {
        events = daemon.events(&chat.id);
        events.iter().any(|e| matches!(e.body, EventBody::AgentState { state: AgentRunState::Idle }))
    });
    let (agent, child): (Vec<_>, Vec<_>) = events.into_iter().partition(|event| event.subagent.is_none());
    assert_placed(&child, Some(&id));
    assert_eq!(child.len(), 3, "its call, the call's result, and its report");
    assert_placed(&agent, None);
    wait_until("the child report on the conversation's launch", || {
        own.read(|log| {
            log.complete()
                && log.window() == Some(Window::LATEST)
                && log.loaded_items().iter().flat_map(|item| &item.invocations).any(|invocation| {
                    invocation.child == id && invocation.report.as_deref() == Some("There's a README here.")
                })
        })
    });
    assert!(!own.read(|log| {
        log.loaded_items().iter().any(|i| matches!(i.body, protocol::client::reader::Body::Diagnostic { .. }))
    }));
    check_window(&own, &agent);
    check_window(&work, &child);
    assert_eq!(crate::support::assistant_text(&child), "There's a README here.");
    let about_it = |event: &&ChatEvent| match &event.body {
        EventBody::SubagentStarted { call: started, .. } => *started == call,
        EventBody::SubagentEnded { subagent: ended, .. } => *ended == id,
        _ => false,
    };
    let [started, ended] = agent.iter().filter(about_it).collect::<Vec<_>>()[..] else {
        panic!("the agent says once that it started and once that it ended {agent:?}")
    };
    assert!(matches!(&started.body, EventBody::SubagentStarted { prompt: Some(prompt), in_background: true, .. }
        if prompt == "Look around."));
    assert!(
        matches!(&ended.body, EventBody::SubagentEnded { outcome: TaskOutcome::Finished, report: Some(report), .. }
        if report == "There's a README here.")
    );
    let by_call = hub.hub().open_transcript(&chat.id, View::Subagent(SubagentId::of_call(&call)));
    check_window(&by_call, &child);
    assert_eq!(by_call.version().loaded_items(), work.version().loaded_items());
}
