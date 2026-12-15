use client_core::session_log::SessionLog;
use protocol::capability::calls::Call;
use protocol::capability::calls::call::{Command, CommandPart};
use protocol::capability::calls::output::Ended;
use protocol::event::EventBody;
use protocol::fixtures::events::{denied, failed, mcp, read, text, typed_call, typed_result};
use protocol::fixtures::{command_output, typed_command};
use protocol::model::Seq;
use serde_json::json;

use super::Groups;
use crate::fixtures::{calls, event, log, result};
use crate::item_key::ItemKey;

fn grouped(log: &SessionLog) -> Vec<(u64, usize, usize)> {
    heads(&Groups::read(log, |_| false), log)
}

fn heads(groups: &Groups, log: &SessionLog) -> Vec<(u64, usize, usize)> {
    let mut heads = Vec::new();
    for event in log.loaded() {
        for i in 0..crate::rows::blocks_of(&event.body).len() {
            let key = crate::rows::around::block_key(event.seq, &event.body, i);
            if let Some(member) = groups.member(&key)
                && member.index == 0
            {
                heads.push((event.seq.get(), i, member.group.count));
            }
        }
    }
    heads
}

fn chat(events: impl IntoIterator<Item = EventBody>) -> SessionLog {
    log((1..).zip(events).map(|(i, body)| event(Seq::new(i), body)))
}

#[test]
fn the_third_call_joins_the_pair_across_messages_and_interleaved_results() {
    let mut log = chat([calls(&["a", "b"]), result("a")]);
    assert!(grouped(&log).is_empty());
    log.apply_event(event(Seq::new(3), calls(&["c"])));
    log.apply_event(event(Seq::new(4), result("b")));
    assert_eq!(grouped(&log), [(1, 0, 3)]);
}

#[test]
fn a_late_failure_or_denial_splits_the_run_and_keeps_the_call_visible() {
    for answer in [failed("d", "Could not read the file"), denied("d", "No", None)] {
        let mut log = chat([calls(&["a", "b", "c", "d", "e", "f", "g"])]);
        let mut groups = Groups::read(&log, |_| false);
        assert_eq!(heads(&groups, &log), [(1, 0, 7)]);
        log.apply_event(event(Seq::new(2), answer));
        groups.update(&log, 1, |_| false, |_| {});
        assert_eq!(heads(&groups, &log), [(1, 0, 3), (1, 4, 3)]);
    }
}

#[test]
fn matching_uses_the_tool_and_server_even_when_the_titles_look_alike() {
    let get = |i: &str, server: &str, tool: &str| mcp(i, i, server, tool, json!({"key":i}));
    let log = chat([
        get("a", "one", "get_item"),
        get("b", "one", "get_item"),
        get("c", "two", "get_item"),
        get("d", "two", "get_item"),
        get("e", "two", "get-item"),
        get("f", "two", "get-item"),
        get("g", "two", "get-item"),
        text("note", "Checking another item."),
        get("h", "two", "get-item"),
    ]);
    assert_eq!(grouped(&log), [(5, 0, 3)]);
}

#[test]
fn a_gap_in_history_keeps_the_loaded_runs_apart() {
    let log = log([event(Seq::new(1), calls(&["a", "b"])), event(Seq::new(3), calls(&["c", "d"]))]);
    assert!(grouped(&log).is_empty());
}

#[test]
fn a_command_drawn_as_a_read_joins_reads_until_it_goes_into_the_background() {
    let parts = vec![CommandPart::Read { path: "depot.log".into() }];
    let tail = Call::Command(Command { parts, ..typed_command("tail -f depot.log") });
    let mut log = chat([
        read("a", "a", "notes.md"),
        read("b", "b", "signals.rs"),
        typed_call("c", "c", tail),
        calls(&["d", "e"]),
    ]);
    assert_eq!(grouped(&log), [(1, 0, 3)]);
    let output = command_output("started", None, Ended::Backgrounded { task: "tail".into() });
    log.apply_event(event(Seq::new(5), typed_result("c", output, false)));
    assert_eq!(grouped(&log), [(3, 0, 3)]);
}

#[test]
fn a_proposal_keeps_its_own_line_between_other_calls_to_the_same_tool() {
    let log = chat([calls(&["a", "b", "c", "d", "e", "f"])]);
    let groups = Groups::read(&log, |id| id.as_str() == "c");
    let at = |index| groups.member(&ItemKey::Event(Seq::new(1), index));
    assert!(at(0).is_none() && at(2).is_none());
    assert_eq!(at(3).unwrap().group.count, 3);
}

#[test]
fn an_invisible_turn_marker_does_not_break_a_run() {
    let scheduled = EventBody::OwnTurn(protocol::capability::turns::OwnTurn::Scheduled);
    let log = chat([calls(&["a", "b"]), scheduled, calls(&["c"])]);
    assert_eq!(grouped(&log), [(1, 0, 3)]);
}

#[test]
fn appending_visits_only_new_calls_and_redraws_the_two_ends_of_the_run() {
    let mut log = chat([calls(&["a"]), calls(&["b"]), calls(&["c"]), result("a")]);
    let mut groups = Groups::read(&log, |_| false);
    let first = log.row_count();
    log.apply_event(event(Seq::new(5), calls(&["d"])));
    log.apply_event(event(Seq::new(6), text("note", "Checking the result.")));
    log.apply_event(event(Seq::new(7), calls(&["e"])));
    let mut redraw = Vec::new();
    let proposal = |id: &protocol::model::ToolUseId| {
        assert!(matches!(id.as_str(), "d" | "e"), "reread {id}");
        false
    };
    groups.update(&log, first, proposal, |rows| redraw.extend(rows));
    assert_eq!(redraw, [0, 2]);
    assert_eq!(heads(&groups, &log), [(1, 0, 4)]);
}
