#![cfg(test)]

use client_core::{Connection, OpenSession, View};
use protocol::capability::calls::Call;
use protocol::client::window::{Filter, INITIAL_ITEMS, Window};
use protocol::event::{AgentRunState, ContentBlock, EventBody, SessionEvent, TaskOutcome};
use protocol::model::{Place, SessionId, SubagentId, ToolUseId};

use crate::support::{Gate, TestDaemon, read_all, wait_for_turn_end, wait_until};

fn subagent_call(client: &Connection, session_id: &SessionId) -> ToolUseId {
    let mut call = None;
    wait_until("the subagent's call", || {
        call = read_all(client, session_id).iter().find_map(|event| match &event.body {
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
fn subagent(client: &Connection, session_id: &SessionId) -> (ToolUseId, SubagentId) {
    let call = subagent_call(client, session_id);
    let mut id = None;
    wait_until("the subagent's start", || {
        id = read_all(client, session_id).iter().find_map(|event| match &event.body {
            EventBody::SubagentStarted { call: started, .. } if *started == call => event.body.subagent_started(),
            _ => None,
        });
        id.is_some()
    });
    let id = id.unwrap();
    assert_ne!(id, SubagentId::of_call(&call), "a test of a subagent named by its call can't tell the two apart");
    (call, id)
}

fn assert_placed(events: &[SessionEvent], subagent: Option<&SubagentId>) {
    for (place, event) in (1..).zip(events) {
        assert_eq!((event.subagent.as_ref(), event.place), (subagent, Place::new(place)), "{event:?}");
    }
}

fn writing(open: &OpenSession) -> String {
    open.read(|log| log.tail().messages.iter().flat_map(|m| &m.blocks).map(|b| b.text.as_str()).collect())
}

fn check_window(open: &OpenSession, events: &[SessionEvent]) {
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
        assert!(log.items().iter().all(|item| events.iter().any(|e| e.seq == item.order.id.seq)));
    });
}

#[test]
fn the_agents_own_events_and_a_subagents_are_read_and_followed_apart() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let report = Gate::new(&daemon, "report");
    client.session_prompt(&session.id, &format!("agent-until:{report}:Look around"), None).unwrap();
    let (call, id) = subagent(&client, &session.id);
    let hub = daemon.hub();
    let own = hub.hub().open_transcript(&session, View::Own);
    let work = hub.hub().open_transcript(&session, View::Subagent(id.clone()));
    wait_until("the subagent to write", || {
        writing(&work).contains("There's") && own.read(client_core::session_log::SessionLog::complete)
    });
    assert!(!writing(&own).contains("There's"));
    report.open();

    // TurnEnded makes the chat idle before the fake agent reports Idle in a separate event.
    wait_for_turn_end(&client, &session.id, 1);
    let mut events = Vec::new();
    wait_until("the agent's idle event", || {
        events = read_all(&client, &session.id);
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
                && log.items().iter().flat_map(|item| &item.invocations).any(|invocation| {
                    invocation.child == id && invocation.report.as_deref() == Some("There's a README here.")
                })
        })
    });
    assert!(
        !own.read(|log| log
            .items()
            .iter()
            .any(|i| matches!(i.body, protocol::client::reader::Body::Diagnostic { .. })))
    );
    check_window(&own, &agent);
    check_window(&work, &child);
    assert_eq!(crate::support::assistant_text(&child), "There's a README here.");
    let about_it = |event: &&SessionEvent| match &event.body {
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
    let by_call = hub.hub().open_transcript(&session, View::Subagent(SubagentId::of_call(&call)));
    check_window(&by_call, &child);
    assert_eq!(by_call.version().items(), work.version().items());
}
