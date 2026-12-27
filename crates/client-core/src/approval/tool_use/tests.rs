use protocol::capability::approvals::Asks;
use protocol::capability::asking::QuestionAnswer;
use protocol::capability::calls::Call;
use protocol::capability::calls::call::{Command, Edit, Fetch, Replace, Replaces, Write};
use protocol::client::reader::Body;
use protocol::fixtures::{self, ApprovalRequest, allow_once, approval_request, asking, deny, plan};
use protocol::model::UseChoice;
use serde_json::{Value, json};

use super::{Given, ToolUseAnswer, ToolUseAsked};
use crate::approval::Approval;

const COMMAND: &str = "rm -rf \"$(cat path)\"\necho done";

fn body(asked: ApprovalRequest) -> Body {
    let ApprovalRequest { approval_id, request, about, asked_by } = asked;
    let tool_use_id = about.tool_use_id().cloned();
    Body::ApprovalRequested { approval_id, request: Box::new(request), tool_use_id, asked_by }
}

fn request(call: Call) -> Body {
    body(approval_request("a", Asks::Call { call }))
}

fn command(command: &str, described: Option<&str>) -> Call {
    Call::Command(Command { description: described.map(str::to_string), ..fixtures::typed_command(command) })
}

#[test]
fn a_command_says_what_its_for_itself_whole_why_and_which_subagent_asks() {
    let call = command(COMMAND, Some("Remove the scratch directory"));
    let mut asked = approval_request("a", Asks::Call { call });
    asked.request.why = Some("Its target is only known once it runs".into());
    asked.asked_by = Some("toolu_agent".into());
    let body = body(asked);

    let asked = ToolUseAsked::of_item(&body).unwrap();

    assert_eq!(asked.tool, "Command", "what the call is, in words, rather than the agent's name for its tool");
    assert_eq!(asked.about, Some("Remove the scratch directory"));
    assert_eq!(asked.given, Some(Given::Command(COMMAND)), "every line of it");
    assert_eq!(asked.reason, Some("Its target is only known once it runs"));
    assert_eq!(asked.asked_by, Some(&"toolu_agent".into()));
}

#[test]
fn a_command_is_for_what_its_agent_said_unless_that_was_only_space() {
    let blank = request(command("ls", Some("  ")));
    let nothing_said = request(command("ls", None));

    assert_eq!(ToolUseAsked::of_item(&blank).unwrap().about, None);
    let nothing_said = ToolUseAsked::of_item(&nothing_said).unwrap();
    assert_eq!((nothing_said.about, nothing_said.reason, nothing_said.asked_by), (None, None, None));
}

#[test]
fn an_edit_or_a_write_is_given_what_it_would_change_and_another_tool_its_main_input() {
    let replace = Replace { old: "a".into(), new: "b".into(), replaces: Replaces::One };
    let edited = Edit { path: "src/lib.rs".into(), edits: vec![replace] };
    let edit = request(Call::Edit(edited.clone()));
    let written = Write { path: "notes.md".into(), content: "# Notes\n".into() };
    let write = request(Call::Write(written.clone()));
    let fetch = request(Call::Fetch(Fetch { url: "https://example.com".into(), asking: None }));

    let edit = ToolUseAsked::of_item(&edit).unwrap();
    let write = ToolUseAsked::of_item(&write).unwrap();

    assert_eq!((edit.tool.as_str(), edit.about), ("Edit", None));
    assert_eq!(edit.given, Some(Given::Edit(&edited)));
    assert_eq!(write.given, Some(Given::Write(&written)));
    assert_eq!((edit.given.unwrap().path(), write.given.unwrap().path()), (Some("src/lib.rs"), Some("notes.md")));
    let fetch = ToolUseAsked::of_item(&fetch).unwrap();
    assert_eq!(fetch.given, Some(Given::MainInput("https://example.com".into())));
    assert_eq!((edit.server, fetch.server), (None, None));
}

#[test]
fn a_tool_with_no_kind_has_a_readable_name_its_server_and_its_whole_input() {
    let input = json!({ "path": "notes.md", "description": "Post the notes", "labels": ["a"] });
    let post = Call::Mcp { server: "team".into(), tool: "post_message".into(), input: input.clone() };
    let body = request(post);

    let asked = ToolUseAsked::of_item(&body).unwrap();

    assert_eq!((asked.tool.as_str(), asked.server), ("Post message", Some(&"team".into())));
    assert_eq!((asked.about, asked.given.as_ref().and_then(Given::path)), (None, None));
    let Some(Given::Input(given)) = asked.given else { panic!("{:?}", asked.given) };
    assert_eq!(serde_json::from_str::<Value>(&given).unwrap(), input);
    assert_eq!(given.lines().count(), 7, "a line for each thing in it");

    let read = |call: Call| -> (String, Option<String>, bool) {
        let body = request(call);
        let asked = ToolUseAsked::of_item(&body).unwrap();
        (asked.tool, asked.server.map(ToString::to_string), asked.given.is_some())
    };
    let of_none = read(Call::Other { tool: "list_open_PR".into(), input: json!({ "query": "signals" }) });
    assert_eq!(of_none, ("List open PR".into(), None, true), "from no server");
    for nothing in [json!({}), Value::Null] {
        let unnamed = read(Call::Mcp { server: "team".into(), tool: " ".into(), input: nothing });
        assert_eq!(unnamed, ("Unknown tool".into(), Some("team".into()), false), "given nothing");
    }
}

#[test]
fn only_a_call_is_a_tools_use() {
    let asks = |asks: Asks| body(approval_request("a", asks));

    assert!(ToolUseAsked::of_item(&asks(Asks::Unknown)).is_none(), "what this build can't read");
    assert!(ToolUseAsked::of_item(&asks(asking(Vec::new()))).is_none());
    assert!(ToolUseAsked::of_item(&asks(plan(""))).is_none());
    assert!(ToolUseAsked::of_item(&Body::Unknown).is_none());
}

#[test]
fn an_answer_allows_or_denies_by_its_place_and_whats_typed_denies_in_those_words() {
    let body = request(command("ls", None));
    let approval = Approval::of_item(&body).unwrap();
    let picked = |rows: &[u32]| QuestionAnswer { picked: rows.to_vec(), typed: None };
    let typed = QuestionAnswer { picked: vec![0], typed: Some("Use the full path".into()) };

    assert_eq!(ToolUseAnswer::ALL, [ToolUseAnswer::Allow, ToolUseAnswer::Deny], "the order every client shows");
    assert_eq!(approval.deciding_tool_use(&picked(&[0])), Some(allow_once()));
    assert_eq!(approval.deciding_tool_use(&picked(&[1])), Some(deny(None)), "with the words left to the adapter");
    assert_eq!(approval.deciding_tool_use(&typed), Some(deny(Some("Use the full path"))), "whatever row came with it");
    for neither in [picked(&[]), picked(&[7]), picked(&[0, 1])] {
        assert_eq!(approval.deciding_tool_use(&neither), None, "{neither:?}");
    }
}

#[test]
fn a_draft_keeps_an_answer_by_name() {
    for answer in ToolUseAnswer::ALL {
        assert_eq!(ToolUseAnswer::of(answer.chosen()), Some(answer));
        assert_eq!(ToolUseAnswer::at(answer.place()), Some(answer));
    }
    assert_eq!(ToolUseAnswer::of(UseChoice::Unknown), None, "one this build doesn't know");
}

#[test]
fn a_typed_command_that_only_reads_is_asked_about_as_a_command() {
    use protocol::capability::calls::call::CommandPart;
    let reads = vec![CommandPart::Read { path: "secrets.env".into() }];
    let call = Call::Command(Command { parts: reads, ..protocol::fixtures::typed_command("cat secrets.env") });
    let body = request(call);

    let asked = ToolUseAsked::of_item(&body).unwrap();

    assert_eq!(asked.given, Some(Given::Command("cat secrets.env")));
}

#[test]
fn a_typed_patch_is_asked_about_by_its_changes() {
    use protocol::capability::calls::call::{FilePatch, Patch, PatchChange};
    let add = PatchChange::Add { content: "fn may_pass() {}".into() };
    let patch = Patch { files: vec![FilePatch { path: "src/signal.rs".into(), change: add }] };
    let body = request(Call::Patch(patch.clone()));

    let asked = ToolUseAsked::of_item(&body).unwrap();

    assert_eq!(asked.tool, "Edit");
    assert_eq!(asked.given, Some(Given::Patch(&patch)));
    assert_eq!(asked.given.as_ref().and_then(Given::path), Some("src/signal.rs"));
    let mut both = patch.clone();
    both.files.push(FilePatch { path: "src/depot.rs".into(), change: PatchChange::Delete });
    assert_eq!(Given::Patch(&both).path(), None, "of no one file");
}

#[test]
fn a_typed_call_of_any_other_kind_is_asked_about_as_its_line_says() {
    use protocol::capability::calls::call::{Schedule, When};
    let schedule = Schedule { prompt: "Check #182's CI".into(), when: When::After { seconds: 1200 } };
    let body = request(Call::Schedule(schedule));

    let asked = ToolUseAsked::of_item(&body).unwrap();

    assert_eq!(
        (asked.tool.as_str(), asked.given),
        ("Schedule a prompt", Some(Given::MainInput("Check #182's CI".into())))
    );
}
