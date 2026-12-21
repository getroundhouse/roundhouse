#![cfg(test)]

use std::num::NonZeroU32;

use client_core::{Hub, OpenSession, View};
use protocol::capability::calls::CallOutput;
use protocol::client::reader::{Field, ItemId, Part, PartRead, Span};
use protocol::client::subscriptions::Subject;
use protocol::client::window::{Filter, INITIAL_ITEMS, Window};
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::model::{Seq, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{command, printed, text};

fn shows(open: &OpenSession, window: Window, item: ItemId) -> bool {
    open.read(|log| log.complete() && log.window() == Some(window) && log.item(item).is_some())
}

#[test]
fn the_reader_looking_back_gets_a_late_result_and_keeps_it_on_reconnect() {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let mut events = vec![command("message", "tool", "cat ledger", None)];
    events.extend((0..INITIAL_ITEMS + 5).map(|i| text(&format!("reply-{i}"), "Checking.")));
    let chat = hub.chat(&workspace, SessionStatus::Running, events);
    let session = hub.session(&chat).unwrap();
    let mut last = hub.events_from(&chat, Seq::FIRST).pop().unwrap();
    hub.wire().refuse(
        |request| matches!(request, ClientRequest::SessionRead(_))
            || matches!(request, ClientRequest::Subscribe(change) if change.start.iter().any(|s| matches!(s.subject, Subject::Session { .. }))),
        ApiError::new(ErrorCode::Unsupported, "no Client 6 session reads"),
    );
    let connect = || hub.connector_with_seven()(&"reader".into()).unwrap();
    let client = Hub::caught_up_on(&connect());
    let earlier = client.open_transcript(&session, View::Own);
    let latest = client.open_transcript(&session, View::Own);
    let first = ItemId { seq: Seq::FIRST, member: 0 };
    let end = ItemId { seq: last.seq, member: 0 };
    waiting::thread::wait("both readers to reach the end", || {
        shows(&earlier, Window::LATEST, end) && shows(&latest, Window::LATEST, end)
    });

    let window = Window::Around { filter: Filter::Conversation, item: first, before: 0, after: 1 };
    earlier.move_window(window);
    waiting::thread::wait("the first command", || shows(&earlier, window, first));
    assert!(earlier.read(|log| log.item(first).unwrap().reply.is_none() && log.item(end).is_none()));

    let (before, _) = earlier.catch_up();
    let output = format!("{}🚦ledger", "x".repeat(65_535));
    let result = hub.following().send_after(&mut last, printed("tool", &output));
    let saved = result.seq;
    let tail = hub.following().send_after(&mut last, text("new", "Done."));
    let newest = ItemId { seq: tail.seq, member: 0 };
    waiting::thread::wait("one linked change and one new message", || {
        shows(&latest, Window::LATEST, newest) && earlier.read(|log| log.through() >= tail.seq)
    });
    assert!(latest.read(|log| log.item(first).is_none()));
    assert!(earlier.read(|log| log.item(newest).is_none()));
    let (updated, changes) = earlier.catch_up();
    assert!(changes.rows.unwrap().contains(&0));
    assert!(before.item(first).unwrap().reply.is_none());
    let part = output_part(&earlier, first, saved, &output);
    assert!(earlier.restore(&part, output.clone()));
    assert_eq!(earlier.version().item(first).unwrap().text(Field::Output), Some(output.as_str()));
    assert_ne!(updated.item(first).unwrap().text(Field::Output), Some(output.as_str()));

    client.carry_on_to(&connect());
    let after = hub.following().send_after(&mut last, text("after", "Next."));
    waiting::thread::wait("both windows to catch up on the new connection", || {
        shows(&latest, Window::LATEST, ItemId { seq: after.seq, member: 0 })
            && shows(&earlier, window, first)
            && earlier.read(|log| log.through() >= after.seq)
    });
    let span = Span { start: 65_536, end: 65_545 };
    let passage = client.read_part(part.clone(), span, NonZeroU32::new(1024).unwrap()).wait().unwrap();
    assert_eq!(passage, PartRead::Slice { part, start: 65_535, text: "🚦ledger".into(), total_bytes: 65_545 });
    assert_eq!(hub.asked().count("session_read"), 0);
    assert!(earlier.take_errors().is_empty() && latest.take_errors().is_empty());
}

fn output_part(open: &OpenSession, first: ItemId, saved: Seq, output: &str) -> Part {
    open.read(|log| {
        let item = log.item(first).unwrap();
        let reply = item.reply.as_ref().unwrap();
        let CallOutput::Command(command) = &reply.output else { panic!("expected a command") };
        assert_eq!(reply.source.seq, saved);
        assert!(output.starts_with(&command.output) && command.output.len() < output.len());
        let partial = item.partials.iter().find(|p| p.field == Field::Output).unwrap();
        assert_eq!(partial.version, saved);
        Part { document: open.document(), item: first, field: partial.field, version: partial.version }
    })
}
