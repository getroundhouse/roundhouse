use client_core::session_log::SessionLog;
use protocol::capability::calls::Call;
use protocol::capability::calls::call::{Command, CommandPart, Runs};
use protocol::capability::calls::output::Ended;
use protocol::event::EventBody;
use protocol::fixtures::events::{
    command, denied, failed, mcp, mcp_said, monitor, read, subagent, text, typed_call, typed_result,
};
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
    for item in log.items() {
        let key = crate::rows::key_of(item);
        if let Some(member) = groups.member(&key)
            && member.index == 0
        {
            let id = item.order.id;
            heads.push((id.seq.get(), usize::try_from(id.member).unwrap(), member.group.count));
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
        let before = log.clone();
        assert_eq!(heads(&groups, &log), [(1, 0, 7)]);
        log.apply_event(event(Seq::new(2), answer));
        groups.update(&log, Groups::unchanged_prefix(&before, &log), |_| false, |_| {});
        assert_eq!(heads(&groups, &log), [(1, 0, 3), (1, 4, 3)]);
    }
}

#[test]
fn a_described_command_breaks_the_group_as_calls_arrive() {
    let mut log = chat([calls(&["a", "b", "c"])]);
    let mut groups = Groups::read(&log, |_| false);
    let before = log.clone();
    log.apply_event(event(Seq::new(2), command("d", "d", "git status", Some("Check the worktree"))));
    log.apply_event(event(Seq::new(3), command("e", "e", "git log", Some("  "))));
    log.apply_event(event(Seq::new(4), calls(&["f", "g"])));

    groups.update(&log, Groups::unchanged_prefix(&before, &log), |_| false, |_| {});

    assert_eq!(heads(&groups, &log), [(1, 0, 3), (3, 0, 3)]);
}

#[test]
fn identical_descriptions_stay_visible_on_each_call() {
    let ids = ["a", "b", "c"];
    let input = json!({"description": "Check the timetable"});
    for events in [
        ids.map(|i| subagent(i, i, "Explore", "Find the timetable", "Look in docs", Runs::Waits)),
        ids.map(|i| monitor(i, i, "tail -f depot.log", "Watch for arrivals", None)),
        ids.map(|i| mcp(i, i, "rail", "lookup", input.clone())),
        ids.map(|i| typed_call(i, i, Call::Other { tool: "lookup".into(), input: input.clone() })),
    ] {
        assert!(grouped(&chat(events)).is_empty());
    }
}

#[test]
fn only_a_nonblank_description_on_the_call_breaks_a_group_of_tool_server_calls() {
    let lookup = |i: &str, input| mcp(i, i, "rail", "lookup", input);
    let log = chat([
        lookup("a", json!({"title":"Departures", "query":"York"})),
        lookup("b", json!({"description":"  \n "})),
        lookup("c", json!({"description":42, "event":{"description":"Arriving"}})),
        lookup("d", json!({"description":"Find the next train"})),
        lookup("e", json!({"prompt":"Next train"})),
    ]);

    assert_eq!(grouped(&log), [(1, 0, 3)]);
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
    assert_eq!(groups_after_backgrounding(None), [(3, 0, 3)]);
    assert!(groups_after_backgrounding(Some("Watch for arrivals")).is_empty());
}

fn groups_after_backgrounding(description: Option<&str>) -> Vec<(u64, usize, usize)> {
    let tail = Call::Command(Command {
        parts: vec![CommandPart::Read { path: "depot.log".into() }],
        description: description.map(str::to_owned),
        ..typed_command("tail -f depot.log")
    });
    let mut log = chat([
        read("a", "a", "notes.md"),
        read("b", "b", "signals.rs"),
        typed_call("c", "c", tail),
        calls(&["d", "e"]),
    ]);
    let mut groups = Groups::read(&log, |_| false);
    let before = log.clone();
    assert_eq!(heads(&groups, &log), [(1, 0, 3)]);

    let output = command_output("started", None, Ended::Backgrounded { task: "tail".into() });
    log.apply_event(event(Seq::new(5), typed_result("c", output, false)));
    groups.update(&log, Groups::unchanged_prefix(&before, &log), |_| false, |_| {});

    heads(&groups, &log)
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
fn looking_in_on_a_command_that_has_its_own_row_does_not_break_a_run() {
    let look = mcp("look", "look", "roundhouse", "get_computer_command", json!({"command_id":"c"}));
    let answered = |answer| grouped(&chat([calls(&["a", "b"]), look.clone(), answer, calls(&["c"])]));

    let told = json!({"command_id":"c", "computer":{"id":"mini", "name":"mini"}, "command":"make", "state":"running"});
    let missing = json!({"code":"unknown_command", "message":"Its result is no longer kept."});
    assert_eq!(answered(mcp_said("look", &told.to_string(), false)), [(1, 0, 3)]);
    assert!(answered(mcp_said("look", &missing.to_string(), true)).is_empty(), "it has a row, which says why");
}

#[test]
fn a_reply_drawn_on_an_earlier_question_keeps_calls_together_even_at_delivery() {
    use protocol::capability::asking::QuestionAnswer;
    use protocol::model::{Place, PromptFrom, QuestionReply};
    use protocol::prompt::Prompt;

    let from = PromptFrom::QuestionReply {
        question_id: "q".into(),
        asked: Seq::FIRST,
        asked_at: Place::new(1),
        reply: Box::new(QuestionReply { by: None, answers: vec![QuestionAnswer::default()] }),
    };
    let answer = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Skipped"), from };
    let mut chat = log([event(Seq::new(10), calls(&["a", "b"])), event(Seq::new(11), answer)]);
    chat.apply_event(event(Seq::new(12), EventBody::PromptTaken { prompt: Seq::new(11) }));
    chat.apply_event(event(Seq::new(13), calls(&["c"])));
    // Both the original place and the delivery are covered by the window after the reply moves.
    let document = protocol::client::reader::Document { chat: "chat".into(), child: None };
    let items = chat.items().iter().map(|i| (**i).clone()).collect();
    let covered = SessionLog::from_items(&document, items);

    assert_eq!(grouped(&covered), [(10, 0, 3)]);
}

#[test]
fn appending_visits_only_new_calls_and_redraws_the_two_ends_of_the_run() {
    let mut log = chat([calls(&["a"]), calls(&["b"]), calls(&["c"]), result("a")]);
    let mut groups = Groups::read(&log, |_| false);
    let before = log.clone();
    log.apply_event(event(Seq::new(5), calls(&["d"])));
    log.apply_event(event(Seq::new(6), text("note", "Checking the result.")));
    log.apply_event(event(Seq::new(7), calls(&["e"])));
    let mut redraw = Vec::new();
    let proposal = |id: &protocol::model::ToolUseId| {
        assert!(matches!(id.as_str(), "d" | "e"), "reread {id}");
        false
    };
    groups.update(&log, Groups::unchanged_prefix(&before, &log), proposal, |rows| redraw.extend(rows));
    assert_eq!(redraw, [0, 2]);
    assert_eq!(heads(&groups, &log), [(1, 0, 4)]);
}
