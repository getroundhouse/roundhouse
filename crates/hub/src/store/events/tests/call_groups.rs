//! What a window says of calls in a row, as each event is recorded.

use protocol::capability::asking::QuestionAnswer;
use protocol::capability::calls::Call;
use protocol::capability::calls::call::{Command, CommandPart, Runs};
use protocol::capability::calls::output::Ended;
use protocol::capability::turns::OwnTurn;
use protocol::client::reader::{Document, ItemId};
use protocol::client::window::{CallGroup, Filter, Window};
use protocol::event::{AgentRunState, ContentBlock, EventBody};
use protocol::fixtures::events::{
    command, denied, failed, mcp, mcp_said, monitor, read, subagent, taken, text, typed_call, typed_result, user_prompt,
};
use protocol::fixtures::{command_output, question, typed_command};
use protocol::model::{ChatQuestion, Place, PromptFrom, QuestionReply, Seq};
use protocol::prompt::Prompt;
use rusqlite::Connection;
use serde_json::json;

use super::super::groups::note_all;
use crate::store::tests::store_with_chat;
use crate::store::{OneValue, Store, lock};

struct Chat {
    store: Store,
    recorded: i64,
    _dir: tempfile::TempDir,
}

impl Chat {
    fn new(events: impl IntoIterator<Item = EventBody>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut chat = Self { store: store_with_chat(dir.path()), recorded: 0, _dir: dir };
        chat.record(events);
        chat
    }

    fn record(&mut self, events: impl IntoIterator<Item = EventBody>) {
        let events: Vec<_> = (self.recorded + 1..).zip(events).collect();
        self.recorded += i64::try_from(events.len()).unwrap();
        self.store.seed_events(&"s".into(), &events).unwrap();
        let mut db = lock(&self.store.writer);
        let noted = standings(&db);
        let tx = db.transaction().unwrap();
        note_all(&tx, None, |_, _| {}).unwrap();
        assert_eq!(noted, standings(&tx), "what each event changed is all there was to change");
    }

    fn read(&self, child: Option<&str>, window: Window) -> Vec<CallGroup> {
        let document = Document { chat: "s".into(), child: child.map(Into::into) };
        self.store.subscription_batch(&document, window, Seq::default(), None).unwrap().groups
    }

    /// Where each starts and how many calls it has.
    fn groups(&self) -> Vec<(u64, u32, u32)> {
        let groups = self.read(None, Window::LATEST);
        groups.iter().map(|group| (group.first.seq.get(), group.first.member, group.calls)).collect()
    }
}

fn standings(db: &Connection) -> Vec<Option<String>> {
    let mut select = db.prepare("SELECT in_group FROM transcript_items ORDER BY doc,seq,member").unwrap();
    select.query_map([], OneValue::read).unwrap().map(Result::unwrap).collect()
}

fn calls(ids: &[&str]) -> EventBody {
    let mut body = typed_call("m", "", Call::Command(typed_command("make")));
    let EventBody::Assistant { blocks, message_id, .. } = &mut body else { unreachable!() };
    let of = |id: &&str| ContentBlock::Call { id: (*id).into(), call: Call::Command(typed_command("make")) };
    (*blocks, *message_id) = (ids.iter().map(of).collect(), None);
    body
}

fn result(id: &str) -> EventBody {
    typed_result(id, command_output("made", Some(0), Ended::Exited), false)
}

fn around(seq: u64, side: u32) -> Window {
    let item = ItemId { seq: Seq::new(seq), member: 0 };
    Window::Around { filter: Filter::Conversation, item, before: side, after: side }
}

#[test]
fn the_third_call_joins_the_pair_across_messages_and_interleaved_results() {
    let mut chat = Chat::new([calls(&["a", "b"]), result("a")]);
    assert!(chat.groups().is_empty());
    chat.record([calls(&["c"]), result("b")]);
    assert_eq!(chat.groups(), [(1, 0, 3)]);
}

#[test]
fn a_window_that_holds_one_call_of_a_group_says_where_all_of_it_is() {
    let ids: Vec<String> = (1..=600).map(|n| format!("c{n}")).collect();
    let mut chat = Chat::new(ids.iter().map(|id| calls(&[id])));
    chat.record([text("m", "Built.")]);

    let of = |window| {
        let [group] = chat.read(None, window)[..] else { panic!("expected one group") };
        (group.first.seq.get(), group.head.id.seq.get(), group.last.id.seq.get(), group.calls)
    };
    assert_eq!(of(around(300, 0)), (1, 300, 600, 600));
    assert_eq!(of(around(300, 5)), (1, 295, 600, 600));
    assert!(chat.read(None, around(601, 0)).is_empty());
}

#[test]
fn a_late_failure_or_denial_splits_the_group() {
    for answer in [failed("d", "Could not read the file"), denied("d", "No", None)] {
        let mut chat = Chat::new([calls(&["a", "b", "c", "d", "e", "f", "g"])]);
        assert_eq!(chat.groups(), [(1, 0, 7)]);
        chat.record([answer]);
        assert_eq!(chat.groups(), [(1, 0, 3), (1, 4, 3)]);
    }
}

#[test]
fn a_dropped_call_splits_the_group() {
    let mut chat = Chat::new([calls(&["a", "b", "c", "d", "e", "f", "g"])]);
    chat.record([EventBody::ToolCallDropped { tool_use_id: "d".into() }]);
    assert_eq!(chat.groups(), [(1, 0, 3), (1, 4, 3)]);
}

#[test]
fn a_call_that_says_what_it_is_for_ends_a_group() {
    let mut chat = Chat::new([calls(&["a", "b", "c"])]);
    chat.record([
        command("d", "d", "git status", Some("Check the worktree")),
        command("e", "e", "git log", Some("  ")),
        calls(&["f", "g"]),
    ]);
    assert_eq!(chat.groups(), [(1, 0, 3), (3, 0, 3)]);

    let ids = ["a", "b", "c"];
    let input = json!({"description": "Check the timetable"});
    for events in [
        ids.map(|i| subagent(i, i, "Explore", "Find the timetable", "Look in docs", Runs::Waits)),
        ids.map(|i| monitor(i, i, "tail -f depot.log", "Watch for arrivals", None)),
        ids.map(|i| mcp(i, i, "rail", "lookup", input.clone())),
        ids.map(|i| typed_call(i, i, Call::Other { tool: "lookup".into(), input: input.clone() })),
    ] {
        assert!(Chat::new(events).groups().is_empty());
    }
}

#[test]
fn only_a_nonblank_description_on_the_call_ends_a_group_of_tool_server_calls() {
    let lookup = |i: &str, input| mcp(i, i, "rail", "lookup", input);
    let chat = Chat::new([
        lookup("a", json!({"title":"Departures", "query":"York"})),
        lookup("b", json!({"description":"  \n "})),
        lookup("c", json!({"description":42, "event":{"description":"Arriving"}})),
        lookup("d", json!({"description":"Find the next train"})),
        lookup("e", json!({"prompt":"Next train"})),
    ]);
    assert_eq!(chat.groups(), [(1, 0, 3)]);
}

#[test]
fn a_group_is_of_one_tool_and_server_even_when_the_titles_look_alike() {
    let get = |i: &str, server: &str, tool: &str| mcp(i, i, server, tool, json!({"key":i}));
    let chat = Chat::new([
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
    assert_eq!(chat.groups(), [(5, 0, 3)]);
}

#[test]
fn a_command_drawn_as_a_read_joins_reads_until_it_goes_into_the_background() {
    for (description, after) in [(None, vec![(3, 0, 3)]), (Some("Watch for arrivals"), vec![])] {
        let tail = Call::Command(Command {
            parts: vec![CommandPart::Read { path: "depot.log".into() }],
            description: description.map(str::to_owned),
            ..typed_command("tail -f depot.log")
        });
        let mut chat = Chat::new([
            read("a", "a", "notes.md"),
            read("b", "b", "signals.rs"),
            typed_call("c", "c", tail),
            calls(&["d", "e"]),
        ]);
        assert_eq!(chat.groups(), [(1, 0, 3)]);

        let output = command_output("started", None, Ended::Backgrounded { task: "tail".into() });
        chat.record([typed_result("c", output, false)]);
        assert_eq!(chat.groups(), after);
    }
}

#[test]
fn a_search_whose_output_comes_in_passages_joins_commands_as_it_is_drawn() {
    let parts = vec![CommandPart::Search { pattern: Some("signal".into()), path: None }];
    let search = Call::Command(Command { parts, ..typed_command("rg signal") });
    let mut chat = Chat::new([calls(&["a", "b"]), typed_call("c", "c", search)]);
    assert!(chat.groups().is_empty());

    let long = command_output(&"signal\n".repeat(100_000), Some(0), Ended::Exited);
    chat.record([typed_result("c", long, false)]);
    assert_eq!(chat.groups(), [(1, 0, 3)]);
}

#[test]
fn a_call_that_makes_or_changes_a_proposal_has_a_separate_line() {
    for tool in ["propose", "revise_proposal", "withdraw_proposal"] {
        let ids = ["a", "b", "c"];
        let of = |server: &str| Chat::new(ids.map(|i| mcp(i, i, server, tool, json!({})))).groups();
        assert!(of("roundhouse").is_empty());
        assert_eq!(of("another"), [(1, 0, 3)]);
    }
}

#[test]
fn what_has_no_line_does_not_end_a_group() {
    let look = mcp("look", "look", "roundhouse", "get_computer_command", json!({"command_id":"c"}));
    let told = json!({"command_id":"c", "computer":{"id":"mini", "name":"mini"}, "command":"make", "state":"running"});
    let missing = json!({"code":"unknown_command", "message":"Its result is no longer kept."});
    let between = |events: Vec<EventBody>| {
        Chat::new([calls(&["a", "b"])].into_iter().chain(events).chain([calls(&["c"])])).groups()
    };

    assert_eq!(between(vec![EventBody::OwnTurn(OwnTurn::Scheduled)]), [(1, 0, 3)]);
    assert_eq!(between(vec![EventBody::AgentState { state: AgentRunState::Idle }]), [(1, 0, 3)]);
    assert_eq!(between(vec![look.clone(), mcp_said("look", &told.to_string(), false)]), [(1, 0, 3)]);
    let failed = between(vec![look, mcp_said("look", &missing.to_string(), true)]);
    assert!(failed.is_empty(), "it has a line, which says why");
}

#[test]
fn a_prompt_ends_a_group_only_where_the_agent_took_it() {
    let mut chat = Chat::new([user_prompt("Build it"), taken(Seq::FIRST), calls(&["a", "b"]), user_prompt("Stop")]);
    chat.record([calls(&["c"])]);
    assert_eq!(chat.groups(), [(3, 0, 3)], "it waits after every call");

    chat.record([taken(Seq::new(4)), calls(&["d", "e"])]);
    assert_eq!(chat.groups(), [(3, 0, 3)]);
    chat.record([calls(&["f"])]);
    assert_eq!(chat.groups(), [(3, 0, 3), (7, 0, 3)]);
}

#[test]
fn an_answer_drawn_on_its_question_does_not_end_a_group() {
    let from = PromptFrom::QuestionReply {
        question_id: "q".into(),
        asked: Seq::FIRST,
        asked_at: Place::new(1),
        reply: Box::new(QuestionReply { by: None, answers: vec![QuestionAnswer::default()] }),
    };
    let answer = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Skipped"), from };
    let questions = vec![ChatQuestion { question: question("Go on?", &[], false), context: None }];
    let asked = EventBody::QuestionAsked { question_id: "q".into(), questions, reply: None, withdrawn: None };
    let chat = Chat::new([asked, calls(&["a", "b"]), answer, taken(Seq::new(3)), calls(&["c"])]);
    assert_eq!(chat.groups(), [(2, 0, 3)]);
}

#[test]
fn a_subagents_calls_are_in_a_row_only_with_its_others() {
    let within = |ids: &[&str]| {
        let mut body = calls(ids);
        let EventBody::Assistant { subagent, .. } = &mut body else { unreachable!() };
        *subagent = Some("child".into());
        body
    };
    let chat = Chat::new([calls(&["a", "b"]), within(&["x", "y"]), calls(&["c"]), within(&["z"])]);

    assert_eq!(chat.groups(), [(1, 0, 3)]);
    let [group] = chat.read(Some("child"), Window::LATEST)[..] else { panic!("expected one group") };
    assert_eq!((group.first.seq.get(), group.last.id.seq.get(), group.calls), (2, 4, 3));
}
