use protocol::capability::calls::call::{CommandPart, FilePatch, Patch, PatchChange};
use protocol::capability::calls::output::{Ended, McpContent};
use protocol::capability::calls::{Call, CallOutput};
use protocol::client::reader::{Body, Delivery, Field, Invocation, Item, ItemId, Partial, Reply};
use protocol::event::ContentBlock;
use protocol::find::Needle;
use protocol::fixtures::{command_output, item, typed_call, typed_command, typed_result, typed_subagent};
use protocol::model::{RevisionNumber, Seq};
use protocol::prompt::{Prompt, PromptFrom};
use serde_json::json;

use super::{Fold, Part, chunked, count, visit};

fn block(block: ContentBlock) -> Item {
    let body = Body::Assistant { message_id: None, model: None, first_index: None, block: Some(block) };
    item(Seq::FIRST, body)
}

fn linked(call: Call, output: CallOutput) -> Item {
    let mut call = block(typed_call("c", call));
    let source = ItemId { seq: Seq::new(2), member: 1 };
    call.reply = Some(Box::new(Reply { source, output, denied: None, is_error: false, images: Vec::new() }));
    call
}

fn matches(item: &Item, query: &str) -> usize {
    let Ok(needle) = Needle::new(query) else { panic!("invalid test query {query:?}") };
    count(item, None, &needle).inline
}

#[test]
fn a_file_read_searches_the_printed_text_but_a_background_command_keeps_its_command_line() {
    let mut command = typed_command("cat timetable.txt");
    command.parts = vec![CommandPart::Read { path: "timetable.txt".into() }];
    let read = |ended| linked(Call::Command(command.clone()), command_output("Local train", Some(0), ended));
    let foreground = read(Ended::Exited);
    let background = read(Ended::Backgrounded { task: "t".into() });

    assert_eq!(matches(&foreground, "cat timetable"), 0);
    assert_eq!(matches(&background, "cat timetable"), 1);
    assert_eq!(matches(&foreground, "Local train"), 1);
    assert_eq!(matches(&background, "Local train"), 1);
}

#[test]
fn a_command_passage_keeps_the_whole_line_and_the_command_that_printed_it() {
    let mut command = typed_command("rg -n needle");
    command.parts = vec![CommandPart::Search { pattern: Some("needle".into()), path: None }];
    let mut call = linked(Call::Command(command), command_output("file.rs:1:needle", Some(0), Ended::Exited));
    let text = format!("file.rs:1:{}needle   ", "é".repeat(20_000));
    let version = call.version(Field::Output).unwrap();
    call.partials.push(Partial { field: Field::Output, version, bytes: text.len() as u64 });

    assert!(chunked(&call));
    assert_eq!(matches(&call, "needle"), 1, "the command, excluding the preview");
    assert_eq!(matches(&call, "rg -n"), 1, "the same command as the passage will show");
    for excerpt in [text.as_str(), "needle   ", "   "] {
        let mut parts = Vec::new();
        visit(&call, None, Some(excerpt), true, &mut |part, opens, shown, markdown| {
            assert_eq!(opens, [Fold::Output]);
            assert!(!markdown);
            parts.push((part, shown.to_string()));
        });
        assert_eq!(parts, [(Part::Command, "rg -n needle".into()), (Part::Output, excerpt.into())]);
    }

    assert!(call.restore(Field::Output, text));
    assert!(chunked(&call));
    assert_eq!(matches(&call, "rg -n"), 1, "restoring the full result keeps the command visible");
}

#[test]
fn a_result_is_found_in_one_row_even_with_its_call_outside_the_window() {
    let output = command_output("needle", Some(1), Ended::Exited);
    let mut result = block(typed_result("c", output, true));
    let needle = Needle::new("needle").unwrap();

    assert_eq!(count(&result, None, &needle).inline, 1);
    result.paired = Some(ItemId { seq: Seq::new(9), member: 2 });
    assert_eq!(count(&result, None, &needle).inline, 0);
}

#[test]
fn a_subagent_s_report_takes_the_place_of_what_its_call_returned() {
    let output = CallOutput::Report { report: "First answer".into() };
    let mut call = linked(Call::Subagent(typed_subagent("See [docs](https://example.org)")), output);
    let start = ItemId { seq: Seq::new(2), member: 0 };
    call.invocations.push(Invocation {
        child: "helper".into(),
        start,
        report: Some("A caf&eacute;".into()),
        outcome: None,
        cause: true,
        end: None,
    });

    assert_eq!(matches(&call, "see docs"), 1);
    assert_eq!(matches(&call, "example.org"), 0);
    assert_eq!(matches(&call, "café"), 1);
    assert_eq!(matches(&call, "First answer"), 0);

    call.invocations[0].report = None;
    assert_eq!(matches(&call, "First answer"), 1);
}

#[test]
fn a_patch_counts_each_path_and_only_the_lines_shown_for_that_file() {
    let content = format!("{}hidden", "shown\n".repeat(300));
    let write = FilePatch { path: "first.rs".into(), change: PatchChange::Add { content } };
    let remove = FilePatch { path: "second.rs".into(), change: PatchChange::Delete };
    let patch = block(typed_call("p", Call::Patch(Patch { files: vec![write, remove] })));

    assert_eq!(matches(&patch, ".rs"), 2);
    assert_eq!(matches(&patch, "shown"), 300);
    assert_eq!(matches(&patch, "hidden"), 0);
    assert_eq!(matches(&patch, "Deleted"), 0);
}

#[test]
fn the_hub_counts_formatted_data_once_and_the_palette_can_visit_the_original() {
    let data = json!({"name":"Park"});
    let content = vec![McpContent::Text { text: data.to_string() }];
    let output = CallOutput::Mcp { content, structured: Some(data), summary: None };
    let call = linked(Call::Mcp { server: "map".into(), tool: "get".into(), input: json!({}) }, output);

    assert_eq!(matches(&call, "Park"), 1);
    assert_eq!(matches(&call, r#""name": "Park""#), 1);
    assert_eq!(matches(&call, r#""name":"Park""#), 0);
    let mut original = Vec::new();
    visit(&call, None, None, false, &mut |part, opens, text, _| {
        if text.contains("Park") {
            assert_eq!(opens, [Fold::Output]);
            original.push(part);
        }
    });
    assert_eq!(original, [Part::Original]);
}

#[test]
fn a_proposal_answer_shows_only_its_current_title_and_the_palette_can_visit_it_while_waiting() {
    let from = PromptFrom::ProposalResponse { proposal: "p".into(), revision: RevisionNumber::FIRST, by: None };
    let body = Body::UserPrompt { client_msg_id: None, prompt: Prompt::new("hidden"), from };
    let mut prompt = item(Seq::FIRST, body);
    let title = Some("  Public title  ");
    let query = Needle::new("title").unwrap();
    prompt.delivery = Delivery::Waiting;

    assert_eq!(count(&prompt, title, &query).inline, 0);
    let mut parts = Vec::new();
    visit(&prompt, title, None, true, &mut |part, _, shown, _| parts.push((part, shown.to_string())));
    assert_eq!(parts, [(Part::Title, "Public title".into())]);

    prompt.delivery = Delivery::Taken(Seq::new(2));
    assert_eq!(count(&prompt, title, &query).inline, 1);
    assert_eq!(matches(&prompt, "hidden"), 0);
}
