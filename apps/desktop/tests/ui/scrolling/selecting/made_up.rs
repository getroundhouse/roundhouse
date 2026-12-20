use gpui_kit::{Bounds, Pixels, TestAppContext};
use protocol::capability::calls::Call;
use protocol::capability::calls::call::Runs;
use protocol::event::{CompactedBy, CompactionOutcome, EventBody, SessionEvent};
use protocol::model::{Seq, SessionId, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{
    self, advised, finished_turn, launched, printed, start_turn, subagent_ended, subagent_started, subagents_listed,
    text, typed_call, user_prompt,
};

use super::super::wait_for_the_list_to_settle;
use super::bounds;
use crate::support::Ui;

pub(super) enum Said {
    Reply(String),
    /// A command, and what it printed.
    Command(&'static str, &'static str),
}

pub(super) type Turn = (String, Vec<Said>);

/// Open on the first chat, kept to its end. The hub goes with the test, so it's returned to be kept, and so is each
/// chat, and where the transcript is.
pub(super) fn open_on_chats(
    cx: &mut TestAppContext,
    chats: Vec<Vec<Turn>>,
) -> (TestHub, Ui<'_>, Vec<SessionId>, Bounds<Pixels>) {
    let (hub, ui, chats, window) = open_on_chats_of(cx, Vec::from_iter(chats.into_iter().map(events)));
    (hub, ui, Vec::from_iter(chats.into_iter().map(|(id, _)| id)), window)
}

/// Gives each chat with the newest of its events, to show it by with [`show`].
pub(super) fn open_on_chats_of(
    cx: &mut TestAppContext,
    chats: Vec<Vec<EventBody>>,
) -> (TestHub, Ui<'_>, Vec<(SessionId, SessionEvent)>, Bounds<Pixels>) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let ids = Vec::from_iter(chats.into_iter().map(|events| hub.chat(&workspace, SessionStatus::Idle, events)));
    let newest = |id: &SessionId| hub.events_from(id, Seq::default()).pop().unwrap();
    let chats = Vec::from_iter(ids.iter().map(|id| (id.clone(), newest(id))));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    let window = show(&mut ui, &chats[0]);
    (hub, ui, chats, window)
}

/// Gives where the transcript is.
pub(super) fn show(ui: &mut Ui<'_>, (chat, newest): &(SessionId, SessionEvent)) -> Bounds<Pixels> {
    ui.activate_chat(chat);
    let last = ui.row_of(newest);
    wait_for_the_list_to_settle(ui, last);
    bounds(ui, "transcript".into())
}

pub(super) fn open_on_a_chat(cx: &mut TestAppContext, turns: Vec<Turn>) -> (TestHub, Ui<'_>, Bounds<Pixels>) {
    let (hub, ui, _, window) = open_on_chats(cx, vec![turns]);
    (hub, ui, window)
}

/// Each reply and each call its own message.
fn events(turns: Vec<Turn>) -> Vec<EventBody> {
    let mut events = Vec::new();
    for (asked, said) in turns {
        start_turn(&mut events, user_prompt(&asked));
        for said in said {
            let message = format!("msg-{}", events.len());
            match said {
                Said::Reply(reply) => events.push(text(&message, &reply)),
                Said::Command(line, output) => {
                    let call = format!("toolu-{}", events.len());
                    events.push(events::command(&message, &call, line, None));
                    events.push(printed(&call, output));
                }
            }
        }
        events.push(finished_turn(12, 0.04));
    }
    events
}

/// `seed` tells it apart from the others.
pub(super) fn prose(paragraphs: usize, seed: usize) -> Said {
    let paragraph = |n| {
        format!(
            "Ledger {seed}, entry {n}: the signal box keeps a ledger of every train that passes, and the lever frame \
             holds each route clear until the train has gone by and the block ahead of it is clear again."
        )
    };
    Said::Reply(Vec::from_fn(paragraphs, paragraph).join("\n\n"))
}

pub(super) fn reply(text: &str) -> Said {
    Said::Reply(text.to_owned())
}

/// An advisor's call and its advice, as the hub records them from Claude.
pub(super) fn advice(n: usize, said: &str) -> Vec<EventBody> {
    let (message, call) = (format!("msg-advisor-{n}"), format!("srvtoolu-{n}"));
    vec![typed_call(&message, &call, Call::Advisor), advised(&message, &call, said)]
}

/// A subagent's call, from its start to its end, as the hub records them from Claude.
pub(super) fn subagent(n: usize, description: &str, asked: &str, report: &str) -> Vec<EventBody> {
    let call = format!("toolu-agent-{n}");
    vec![
        events::subagent(&format!("msg-agent-{n}"), &call, "Explore", description, asked, Runs::Background),
        subagent_started(&call, "Explore", description, asked),
        subagents_listed(&[(&call, description)]),
        launched(&call),
        subagent_ended(&call, report, 1_500),
        subagents_listed(&[]),
    ]
}

/// A command's call and what it printed, as the hub records them from Claude.
pub(super) fn command(n: usize, command: &str, output: &str) -> Vec<EventBody> {
    let call = format!("toolu-command-{n}");
    vec![events::command(&format!("msg-command-{n}"), &call, command, None), printed(&call, output)]
}

pub(super) fn compacted(summary: &str) -> EventBody {
    let outcome = CompactionOutcome::Compacted {
        by: CompactedBy::Asked,
        before_tokens: Some(16_000),
        after_tokens: Some(4_000),
        took_ms: Some(1_500),
        summary: Some(summary.to_owned()),
    };
    EventBody::AgentCompacted { asked: None, keeping: None, outcome }
}
