use client_core::transcript_log::TranscriptLog;
use protocol::capability::calls::call::{
    CellEdit, Command, CommandPart, Fetch, FilePatch, FindFiles, NotebookEdit, Patch, PatchChange, PatchHunk, Read,
    Search, Shows, WebSearch,
};
use protocol::capability::calls::output::{Ended, FileOutcome, Found, FoundLine, Lines, Paths, WebResult};
use protocol::capability::calls::{Call, CallOutput};
use protocol::client::reader::{Body, Delivery, Document, Invocation, Item, ItemId, Reply};
use protocol::event::{ChatEvent, ContentBlock, EventBody, FileChange, Hunk, HunkLine, LineMark};
use protocol::find::Needle;
use protocol::model::{Place, Seq};
use protocol::prompt::{Prompt, PromptFrom};

use super::count::{At, Counts};
use super::first_match;
use super::query::Query;
use crate::fixtures::{event, log};
use crate::transcript::Model;

fn needle(query: &str) -> Needle {
    Needle::new(query).unwrap()
}

fn agent_says(text: &str) -> EventBody {
    let blocks = vec![ContentBlock::text(text)];
    EventBody::Assistant { message_id: None, subagent: None, model: None, blocks, first_index: None }
}

fn runs(id: &str, command: &str) -> EventBody {
    let call = Call::Command(protocol::fixtures::typed_command(command));
    let blocks = vec![protocol::fixtures::typed_call(id, call)];
    EventBody::Assistant { message_id: None, subagent: None, model: None, blocks, first_index: None }
}

fn printed(id: &str, text: &str) -> EventBody {
    let output = protocol::fixtures::command_output(text, Some(0), Ended::Exited);
    EventBody::AgentUser { subagent: None, blocks: vec![protocol::fixtures::typed_result(id, output, false)] }
}

/// An event at `place`, with a `seq` far from it, as the agent's are once a subagent has worked.
fn placed(place: u64, body: EventBody) -> ChatEvent {
    ChatEvent { place: Place::new(place), ..event(Seq::new(place * 3), body) }
}

fn local(log: &TranscriptLog, text: &str) -> Counts {
    let mut query = Query::new(needle(text), log.through());
    query.count_held(log, &Model::default(), 0..log.row_count());
    query.counts
}

#[test]
fn what_the_log_holds_is_counted_by_the_rows_that_draw_it() {
    let log = log([
        placed(1, agent_says("the lexer")),
        placed(2, agent_says("the parser")),
        placed(3, runs("run", "cargo test")),
    ]);

    assert_eq!(local(&log, "parser").rows(), [(1, 1)], "the row, even when its sequence is different");
}

#[test]
fn a_result_that_comes_after_its_call_is_counted_in_the_call_s_row() {
    let mut query = Query::new(needle("failed"), Seq::FIRST);
    let before = log([event(Seq::FIRST, runs("run", "cargo test"))]);
    query.count_held(&before, &Model::default(), 0..1);
    assert_eq!(query.counts.total(), 0);

    let after = log([
        event(Seq::new(1), runs("run", "cargo test")),
        event(Seq::new(2), printed("run", "test parser ... FAILED")),
    ]);
    query.count_held(&after, &Model::default(), 0..2);

    assert_eq!(query.counts.rows(), [(0, 1)], "only the call draws what came back");
}

#[test]
fn a_subagent_s_call_counts_the_report_from_that_invocation() {
    let call = Call::Subagent(protocol::fixtures::typed_subagent("Look around"));
    let mut item = assistant(3, 0, protocol::fixtures::typed_call("helper", call));
    assert_eq!(counted(vec![item.clone()]).total(), 0);
    item.invocations.push(Invocation {
        start: ItemId { seq: Seq::new(4), member: 0 },
        child: "child".into(),
        cause: false,
        end: Some(ItemId { seq: Seq::new(40), member: 0 }),
        outcome: Some(protocol::event::TaskOutcome::Finished),
        report: Some("The parser is fixed".into()),
    });

    assert_eq!(counted(vec![item]).rows(), [(2, 1)]);
}

#[test]
fn a_row_the_log_lets_go_of_keeps_what_it_was_counted_as() {
    let mut query = Query::new(needle("parser"), Seq::FIRST);
    let first = log([event(Seq::new(5), agent_says("parser and parser"))]);
    query.count_held(&first, &Model::default(), 4..5);
    let held = log([event(Seq::FIRST, agent_says("the parser"))]);

    query.count_held(&held, &Model::default(), 0..10);

    assert_eq!(query.counts.rows(), [(0, 1), (4, 2)]);
}

fn assistant(seq: u64, member: u32, block: ContentBlock) -> Item {
    let body = Body::Assistant { message_id: None, model: None, first_index: None, block: Some(block) };
    let mut item = protocol::fixtures::item(Seq::new(seq), body);
    item.order.id.member = member;
    item
}

fn counted(items: Vec<Item>) -> Counts {
    let document = Document { chat: "chat".into(), child: None };
    local(&TranscriptLog::from_items(&document, items), "parser")
}

#[test]
fn the_call_counts_its_distant_result_in_its_display_row() {
    let command = Call::Command(protocol::fixtures::typed_command("cargo test"));
    let mut item = assistant(2, 0, protocol::fixtures::typed_call("run", command));
    let output = protocol::fixtures::command_output("parser failed", Some(1), Ended::Exited);
    item.reply = Some(Box::new(Reply {
        source: ItemId { seq: Seq::new(1200), member: 1 },
        output,
        is_error: true,
        denied: None,
        images: vec![],
    }));
    let results = counted(vec![item]);
    assert_eq!(results.rows(), [(1, 1)]);
    assert_eq!(results.next(None).unwrap().order.id.seq, Seq::new(2));
}

#[test]
fn a_prompt_counts_where_it_was_taken() {
    let mut item = assistant(4, 0, ContentBlock::text(""));
    item.body = Body::UserPrompt { client_msg_id: None, prompt: Prompt::new("the parser"), from: PromptFrom::Person };
    item.delivery = Delivery::Taken(Seq::new(6));
    item.order.position = Place::new(6);
    let results = counted(vec![item]);
    assert_eq!(results.rows(), [(5, 1)]);
    assert_eq!(results.next(None).unwrap().order.id.seq, Seq::new(4));
}

#[test]
fn a_window_starting_between_members_counts_only_visible_markdown() {
    let counts = counted(vec![
        assistant(9, 1, ContentBlock::text("[link](https://example.org/parser)")),
        assistant(9, 3, ContentBlock::text("the **parser** and parser")),
    ]);
    assert_eq!(counts.rows(), [(8, 2)]);
    assert_eq!(counts.next(None).unwrap().order.id.member, 3);
}

#[test]
fn a_single_character_search_stays_local() {
    for short in ["z", "   é ", "  "] {
        assert!(!super::query::long_enough(&needle(short)));
    }
    assert!(super::query::long_enough(&needle("éé")));
}

#[test]
fn the_first_match_is_shown_once_nothing_above_it_can_hold_another() {
    let mut counts = Counts::default();
    let order = assistant(11, 0, ContentBlock::text("hit")).order;
    let first = At { order, nth: 0 };
    counts.set(order, 1);
    counts.set(assistant(51, 0, ContentBlock::text("hit")).order, 1);
    let around_it = log((6..=11).map(|seq| event(Seq::new(seq), agent_says("nothing to see"))));
    let only_it = log([event(Seq::new(11), agent_says("nothing to see"))]);

    assert_eq!(first_match(&counts, 5, false, &around_it), Some(first), "every row above it is held");
    assert_eq!(first_match(&counts, 5, false, &only_it), None, "one above it may hold another");
    assert_eq!(first_match(&counts, 5, true, &only_it), Some(first), "until every match is counted");
    assert_eq!(first_match(&counts, 60, false, &around_it), None);
    assert_eq!(first_match(&counts, 60, true, &around_it), Some(first), "none below: the first of all");
}

fn typed(id: &str, call: Call) -> EventBody {
    let blocks = vec![protocol::fixtures::typed_call(id, call)];
    EventBody::Assistant { message_id: None, subagent: None, model: None, blocks, first_index: None }
}

fn came_back(id: &str, output: CallOutput) -> EventBody {
    EventBody::AgentUser { subagent: None, blocks: vec![protocol::fixtures::typed_result(id, output, false)] }
}

fn failed_back(id: &str, output: CallOutput) -> EventBody {
    EventBody::AgentUser { subagent: None, blocks: vec![protocol::fixtures::typed_result(id, output, true)] }
}

fn added(text: &str) -> Vec<HunkLine> {
    vec![HunkLine { mark: LineMark::Added, text: text.into() }]
}

#[test]
fn a_typed_file_call_is_found_as_its_row_draws_it() {
    let read = Call::Read(Read { path: "src/signal.rs".into(), lines: None, pages: None });
    let lines = CallOutput::Lines(Lines { first: 40, lines: vec!["fn may_pass(&self) -> bool {".into()], total: None });
    let update =
        PatchChange::Update { move_to: None, hunks: vec![PatchHunk { after: None, lines: added("worked out") }] };
    let patch = Call::Patch(Patch {
        files: vec![
            FilePatch { path: "src/signal.rs".into(), change: update },
            FilePatch { path: "src/depot.rs".into(), change: PatchChange::Add { content: "may_pass".into() } },
            FilePatch { path: "src/yard.rs".into(), change: PatchChange::Delete },
            FilePatch {
                path: "src/sidings.rs".into(),
                change: PatchChange::Update { move_to: Some("src/yard/sidings.rs".into()), hunks: Vec::new() },
            },
        ],
    });
    let hunks = vec![Hunk { old_start: 3, new_start: 3, lines: added("may_pass, as it came back") }];
    let signal = FileOutcome {
        path: "src/signal.rs".into(),
        change: Some(FileChange::Changed { hunks }),
        moved_to: None,
        diagnostics: Vec::new(),
    };
    let reads = vec![CommandPart::Read { path: "notes.md".into() }];
    let cat = Call::Command(Command { parts: reads, ..protocol::fixtures::typed_command("cat notes.md") });
    let printed = protocol::fixtures::command_output("may_pass is unchanged", Some(0), Ended::Exited);
    let tailed = vec![CommandPart::Read { path: "depot.log".into() }];
    let tail = Call::Command(Command { parts: tailed, ..protocol::fixtures::typed_command("tail -f depot.log") });
    let went_on = Ended::Backgrounded { task: "tail".into() };
    let tailing = protocol::fixtures::command_output("depot up", None, went_on);
    let cell =
        NotebookEdit { path: "a.ipynb".into(), cell: None, source: "may_pass()".into(), does: CellEdit::Replace };
    let log = log([
        placed(1, typed("read", read)),
        placed(2, came_back("read", lines)),
        placed(3, typed("patch", patch)),
        placed(4, came_back("patch", CallOutput::Changed { files: vec![signal] })),
        placed(5, typed("cat", cat)),
        placed(6, came_back("cat", printed)),
        placed(7, typed("cell", Call::NotebookEdit(cell))),
        placed(8, typed("tail", tail)),
        placed(9, came_back("tail", tailing)),
    ]);
    let counted = |query| local(&log, query).rows();

    assert_eq!(counted("may_pass"), [(0, 1), (2, 2), (4, 1), (6, 1)]);
    assert_eq!(counted("worked out"), [], "what came back says what the patch did");
    assert_eq!(counted("yard"), [(2, 2)], "a file it deleted, and where one it moved went");
    assert_eq!(counted("cat "), [], "a command that only reads is drawn as reading, without the command");
    assert_eq!(counted("replace"), [], "a notebook's cell is drawn as what it holds, not as the call's input");
    assert_eq!(counted("tail -f"), [(7, 1)], "one that went on in the background is drawn as a command, which says so");
}

#[test]
fn a_typed_search_or_call_of_the_web_is_found_as_its_row_draws_it() {
    let search = Call::Search(Search { pattern: "may_pass".into(), path: None, files: None, shows: Shows::Lines });
    let line = FoundLine { path: "src/signal.rs".into(), line: 3, text: "fn may_pass() {".into() };
    let lines = CallOutput::Found(Found::Lines { lines: vec![line], truncated: false });
    let find = Call::FindFiles(FindFiles { pattern: "**/may_pass*".into(), path: None });
    let paths = CallOutput::Paths(Paths { paths: vec!["tests/may_pass.rs".into()], truncated: false });
    let searches = vec![CommandPart::Search { pattern: Some("may_pass".into()), path: None }];
    let rg = Call::Command(Command { parts: searches, ..protocol::fixtures::typed_command("rg -n may_pass") });
    let printed = protocol::fixtures::command_output("src/depot.rs:8:may_pass();\n", Some(0), Ended::Exited);
    let url = "https://example.org/may_pass";
    let fetch = Call::Fetch(Fetch { url: url.into(), asking: Some("Does may_pass block?".into()) });
    let page = CallOutput::Page { url: url.into(), status: Some(200), text: "may_pass never blocks.".into() };
    let web =
        |query: &str| Call::WebSearch(WebSearch { query: query.into(), only_domains: vec![], not_domains: vec![] });
    let found = WebResult { title: "may_pass, explained".into(), url: "https://example.org/a".into(), snippet: None };
    let pages = CallOutput::WebResults { results: vec![found], summary: Some("It checks may_pass.".into()) };
    let words = CallOutput::Words { text: "may_pass is the signal's check.".into() };
    let gone = vec![CommandPart::Search { pattern: Some("may_pass".into()), path: Some("gone".into()) }];
    let failed = Call::Command(Command { parts: gone, ..protocol::fixtures::typed_command("rg -n may_pass gone") });
    let missing = protocol::fixtures::command_output("rg: gone: No such file or directory", Some(2), Ended::Exited);
    let log = log([
        placed(1, typed("search", search)),
        placed(2, came_back("search", lines)),
        placed(3, typed("find", find)),
        placed(4, came_back("find", paths)),
        placed(5, typed("rg", rg)),
        placed(6, came_back("rg", printed)),
        placed(7, typed("fetch", fetch)),
        placed(8, came_back("fetch", page)),
        placed(9, typed("web", web("signals"))),
        placed(10, came_back("web", pages)),
        placed(11, typed("said", web("aspects"))),
        placed(12, came_back("said", words)),
        placed(13, typed("failed", failed)),
        placed(14, failed_back("failed", missing)),
    ]);
    let counted = |query| local(&log, query).rows();

    assert_eq!(counted("may_pass"), [(0, 2), (2, 2), (4, 2), (6, 3), (8, 2), (10, 1), (12, 1)]);
    assert_eq!(counted("No such file"), [(12, 1)], "what went wrong, under a search that failed");
    assert_eq!(counted("signal.rs"), [(0, 1)], "the file a match is in");
    assert_eq!(counted("rg -n"), [], "a command that only searches is drawn as searching, without the command");
}
