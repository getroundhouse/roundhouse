use client_core::calls::{Recorded, Returned};
use client_core::records::Snapshot;
use client_core::tool_servers::ToolServerNames;
use protocol::capability::calls::call::{Read, Search, Shows};
use protocol::capability::calls::output::{Ended, McpContent};
use protocol::capability::calls::{Call, CallOutput};
use protocol::event::{
    Again, AgentTask, ContentBlock, Denied, EndedTask, FailureKind, RequestFailure, TaskKind, TaskOutcome, TaskTool,
};
use protocol::fixtures;
use protocol::model::{
    EndedWait, FollowEnd, FollowEnded, FollowNews, PullRequestNumber, RevisionNumber, Seq, ToolServer, ToolServerName,
};
use protocol::prompt::PromptFrom;
use serde_json::json;

use super::{Printer, called, came_back, denial, own_turn, prompted, request_failed, started};

fn task(id: &str, kind: TaskKind) -> AgentTask {
    AgentTask { description: Some(format!("Do {id}")), ..AgentTask::new(id, kind) }
}

#[test]
fn a_list_of_background_tasks_said_again_with_a_kind_changed_prints_once() {
    let mut printer = Printer::default();
    let listed = [task("a", TaskKind::Command), task("b", TaskKind::Command)];
    let again = [task("a", TaskKind::Command), task("b", TaskKind::Monitor)];

    assert_eq!(printer.newly_running(&listed).as_deref(), Some("running in the background: Do a, Do b"));
    assert_eq!(printer.newly_running(&again), None);
    assert_eq!(printer.newly_running(&listed[..1]).as_deref(), Some("running in the background: Do a"));
    assert_eq!(printer.newly_running(&[]).as_deref(), Some("running in the background: nothing"));
    assert_eq!(printer.newly_running(&listed[..1]).as_deref(), Some("running in the background: Do a"));
}

#[test]
fn a_background_task_of_an_mcp_servers_tool_prints_the_persons_name_for_the_server() {
    let northwind =
        ToolServer { name: ToolServerName::stored("Linear (Northwind)".into()), ..fixtures::tool_server("t") };
    let records = crate::run::held(fixtures::chat_with_tool_servers(vec![northwind]));
    let names = records.tool_server_names(&"s".into());
    let mut export = task("a", TaskKind::Command);
    export.tool = Some(TaskTool { server: "Linear_Northwind".into(), tool: "export_issues".into() });
    let printed = Printer::naming(records, &"s".into()).newly_running(std::slice::from_ref(&export));

    assert_eq!(printed.as_deref(), Some("running in the background: Linear (Northwind): Export issues"));
    let ended = EndedTask { task: export, outcome: TaskOutcome::Finished, wait: None };
    let said = "the agent picked up by itself, after: Linear (Northwind): Export issues finished";
    assert_eq!(own_turn(&[ended], &names), said);
}

#[test]
fn a_call_says_what_it_s_about_as_every_client_does() {
    let said = |call: Call| called(Recorded::of(&fixtures::typed_call("c", call)).unwrap());
    let search = Search { pattern: "fn main".into(), path: Some("src".into()), files: None, shows: Shows::Lines };
    let read = Read { path: "src/a.rs".into(), lines: None, pages: None };
    let other = Call::Other { tool: "seek".into(), input: json!({ "path": "src", "pattern": "fn main" }) };

    assert_eq!(said(Call::Command(fixtures::typed_command("\ncargo test\n--workspace"))), "Command: cargo test");
    assert_eq!(said(Call::Read(read)), "Read: src/a.rs");
    assert_eq!(said(Call::Search(search)), "Search: fn main", "by what it looks for");
    assert_eq!(said(other), "seek: src", "any tool, by the first of its usual inputs");
    assert_eq!(said(Call::Advisor), "Ask the advisor", "it takes no input");
}

#[test]
fn a_start_names_the_workspace_that_reports_the_call_in_this_chat() {
    let mut workspace = fixtures::workspace("w");
    workspace.name = "lisbon".into();
    workspace.started_by = protocol::model::StartedBy::Session { session_id: "s".into(), call: Some("c".into()) };
    let mut held = client_core::records::HubRecords::default();
    held.apply_record(protocol::model::Record::Workspace(workspace));
    let printer = Printer::naming(held.snapshot(), &"s".into());
    let block = fixtures::typed_call(
        "c",
        Call::Mcp {
            server: "roundhouse".into(),
            tool: "start_workspace".into(),
            input: json!({"prompt":"Fix the parser"}),
        },
    );
    let call = Recorded::of(&block).unwrap();
    assert_eq!(
        printer.tool(&"s".into(), &"c".into(), call),
        "Started lisbon (roundhouse://workspace/w): Fix the parser"
    );
    assert_eq!(printer.tool(&"other".into(), &"c".into(), call), called(call));
}

#[test]
fn a_chat_start_prints_the_link_to_that_chat() {
    let mut held = client_core::records::HubRecords::default();
    let mut chat = fixtures::session("review");
    chat.title = protocol::model::Title::tidied("Review the parsers");
    chat.started_by = protocol::model::StartedBy::Session { session_id: "s".into(), call: Some("c".into()) };
    held.apply_record(protocol::model::Record::Session(chat));
    let printer = Printer::naming(held.snapshot(), &"s".into());
    let block = fixtures::typed_call(
        "c",
        Call::Mcp {
            server: "roundhouse".into(),
            tool: "start_chat".into(),
            input: json!({"prompt":"Review this change"}),
        },
    );
    let call = Recorded::of(&block).unwrap();
    assert_eq!(
        printer.tool(&"s".into(), &"c".into(), call),
        "Started Review the parsers (roundhouse://chat/review): Review this change"
    );
}

#[test]
fn only_a_roundhouse_call_names_the_destination_chat() {
    let mut held = client_core::records::HubRecords::default();
    let mut chat = fixtures::session("review");
    chat.title = protocol::model::Title::tidied("Review the parsers");
    held.apply_record(protocol::model::Record::Session(chat));
    let printer = Printer::naming(held.snapshot(), &"s".into());
    let line = |server: &str, tool: &str| {
        let block = fixtures::typed_call(
            "m",
            Call::Mcp {
                server: server.into(),
                tool: tool.into(),
                input: if tool == "prompt_chat" {
                    json!({"chat":"roundhouse://chat/review","text":"Check the fixtures"})
                } else {
                    json!({"chat":"roundhouse://chat/review"})
                },
            },
        );
        printer.tool(&"s".into(), &"m".into(), Recorded::of(&block).unwrap())
    };
    assert_eq!(
        line("roundhouse", "prompt_chat"),
        "Message Review the parsers (roundhouse://chat/review): Check the fixtures"
    );
    assert_eq!(line("roundhouse", "follow_chat"), "Following Review the parsers (roundhouse://chat/review)");
    assert!(!line("another", "prompt_chat").starts_with("Message "));
}

fn printed(block: &ContentBlock) -> Vec<String> {
    came_back(&Returned::of(block).expect("a result"))
}

#[test]
fn an_mcp_result_prints_both_fields_even_when_they_agree() {
    let content = vec![McpContent::Text { text: r#"{"platform":4}"#.into() }];
    let output = CallOutput::Mcp { content, structured: Some(json!({"platform": 4})), summary: None };
    let block = fixtures::typed_result("c", output, false);

    assert_eq!(printed(&block), [r#"tool result: {"platform":4}"#, "  {", r#"    "platform": 4"#, "  }"]);
}

#[test]
fn a_failed_result_says_how_the_command_exited() {
    let words = |text: &str| CallOutput::Words { text: text.into() };
    let failed =
        fixtures::typed_result("c", fixtures::command_output("ls: x: No such file", Some(2), Ended::Exited), true);

    assert_eq!(printed(&failed), ["tool error, exit 2: ls: x: No such file"]);
    assert_eq!(printed(&fixtures::typed_result("c", words("no such tool"), true)), ["tool error: no such tool"]);
    assert_eq!(printed(&fixtures::typed_result("c", words("a.rs"), false)), ["tool result: a.rs"]);
    let timed_out =
        fixtures::typed_result("c", fixtures::command_output("still building", None, Ended::TimedOut), true);
    assert_eq!(printed(&timed_out), ["tool error, timed out: still building"]);
}

#[test]
fn a_typed_result_prints_as_much_as_any_other() {
    let long = (1..=9).map(|line| format!("line {line}")).collect::<Vec<_>>().join("\n");
    let words = |text: &str| CallOutput::Words { text: text.into() };
    let with_an_image =
        fixtures::with_images(fixtures::typed_result("c", words("a screenshot"), false), vec![fixtures::image("i")]);
    let backgrounded = Ended::Backgrounded { task: "t".into() };
    let in_the_background =
        fixtures::typed_result("c", fixtures::command_output("Compiling", None, backgrounded), false);

    let first = printed(&fixtures::typed_result("c", words(&long), false));
    assert_eq!(first[..2], ["tool result: line 1", "  line 2"]);
    assert_eq!(first.last().map(String::as_str), Some("  ... 3 more lines"));
    assert_eq!(printed(&with_an_image), ["tool result: a screenshot [1 image]"]);
    assert_eq!(printed(&fixtures::typed_denied("c", "The user said no", Some("Not that"))), ["tool denied: Not that"]);
    let encrypted = fixtures::typed_result("c", CallOutput::Encrypted, false);
    assert_eq!(printed(&encrypted), ["tool result: encrypted, for the model alone"]);
    assert_eq!(printed(&in_the_background), ["tool result, went on in the background: Compiling"]);
    let any_other = fixtures::typed_result("c", CallOutput::Backgrounded { task: Some("t".into()) }, false);
    assert_eq!(printed(&any_other), ["tool result, went on in the background"], "nothing came back but that");
}

#[test]
fn an_agent_started_on_another_build_than_its_chat_s_last_says_it_was_updated() {
    let said = "agent resumed, pid 7, Roundhouse chat worker updated from 0.9.0 to 1.0.0";
    assert_eq!(started(7, true, Some("1.0.0"), Some("0.9.0")), said);
    assert_eq!(started(7, false, Some("1.0.0"), None), "agent started, pid 7");
    assert_eq!(started(7, true, None, None), "agent resumed, pid 7", "one recorded before builds were");
}

#[test]
fn a_subagents_end_says_which_it_was() {
    let mut printer = Printer::default();
    printer.subagent(Seq::new(1), Some("Find the tests"), &"toolu_a".into());
    printer.subagent(Seq::new(2), None, &"toolu_b".into());

    assert_eq!(printer.ending(&"toolu_a".into(), TaskOutcome::Finished), "a subagent finished: Find the tests");
    assert_eq!(printer.ending(&"toolu_b".into(), TaskOutcome::Stopped), "a subagent stopped: toolu_b");
    assert_eq!(
        printer.ending(&"toolu_c".into(), TaskOutcome::Failed),
        "a subagent failed: toolu_c",
        "one it didn't see start"
    );
}

#[test]
fn a_denied_call_says_so_with_what_the_person_said_rather_than_failing() {
    let said = Denied { said: Some("Use the full path\nand say so".into()) };

    assert_eq!(denial(&said), "tool denied: Use the full path");
    assert_eq!(denial(&Denied::default()), "tool denied");
}

#[test]
fn a_turn_the_agent_started_by_itself_says_which_tasks_it_heard_had_ended() {
    let ended = |id: &str, description: Option<&str>, outcome| EndedTask {
        task: AgentTask { description: description.map(String::from), ..AgentTask::new(id, TaskKind::Command) },
        outcome,
        wait: None,
    };

    let said_of = |ended: &[EndedTask]| own_turn(ended, &ToolServerNames::default());

    let said =
        said_of(&[ended("b1", Some("Run the tests"), TaskOutcome::Failed), ended("b2", None, TaskOutcome::Finished)]);

    assert_eq!(
        said, "the agent picked up by itself, after: Run the tests failed; b2 finished",
        "by its ID with no name"
    );
    let mut wait = ended("k3", Some("roundhouse/wait_for_pull_requests"), TaskOutcome::Failed);
    wait.task.kind = TaskKind::Wait;
    let unrecorded = "the agent picked up by itself, after: waited on a pull request (failed)";
    assert_eq!(said_of(std::slice::from_ref(&wait)), unrecorded, "not by its tool's name");
    let mut kept = fixtures::pull_request_wait("k3");
    kept.ended = Some(FollowEnded { at_ms: 2, how: FollowEnd::CalledOffByPerson });
    wait.wait = Some(EndedWait::from(&kept));
    let as_the_app_says = "the agent picked up by itself, after: waited on #7 for required checks (Stopped)";
    assert_eq!(said_of(&[wait]), as_the_app_says, "from the hub's record, not the agent's word");
    assert_eq!(said_of(&[]), "the agent picked up by itself");
}

#[test]
fn a_failed_request_that_repeats_the_one_before_says_how_many_times_in_a_row() {
    let failure =
        RequestFailure { message: "You've hit your limit.".into(), kind: FailureKind::Limit, resets_at_ms: None };

    assert_eq!(request_failed(&failure, None), "request failed: You've hit your limit.");
    let again = Again { previous: Seq::new(12), times: 3 };
    assert_eq!(request_failed(&failure, Some(again)), "request failed again, 3 times in a row: You've hit your limit.");
}

#[test]
fn chat_questions_show_context_and_direct_the_person_to_the_app_once_per_card() {
    use protocol::model::ChatQuestion;

    let color = ChatQuestion {
        question: fixtures::question("Which color?", &["Red", "Blue"], false),
        context: Some("This sets the background.".into()),
    };
    let note = ChatQuestion { question: fixtures::question("What should the label say?", &[], false), context: None };
    assert_eq!(
        super::questions::in_chat(&[color, note]),
        [
            "QUESTION: Which color?",
            "  This sets the background.",
            "  1. Red",
            "  2. Blue",
            "QUESTION: What should the label say?",
            "  Answer in the app.",
        ]
    );
}

#[test]
fn a_prompt_says_whether_the_person_wrote_it_another_chats_agent_did_or_the_hub_did() {
    use protocol::capability::asking::QuestionAnswer;
    use protocol::model::{Place, QuestionReply};

    let reply = |by| PromptFrom::QuestionReply {
        question_id: "q".into(),
        asked: Seq::FIRST,
        asked_at: Place::new(1),
        reply: Box::new(QuestionReply { by, answers: vec![QuestionAnswer::default()] }),
    };
    let answer = PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: RevisionNumber::FIRST };

    assert_eq!(prompted(&Snapshot::default(), &PromptFrom::Person, "Fix it", &[]), "you: Fix it");
    assert_eq!(prompted(&Snapshot::default(), &reply(None), "Skipped", &[]), "hub, with your response: Skipped");
    assert_eq!(
        prompted(&Snapshot::default(), &reply(Some("s-split".into())), "Skipped", &[]),
        "hub, with a response from chat roundhouse://chat/s-split: Skipped"
    );
    assert_eq!(prompted(&Snapshot::default(), &answer, "I chose B", &[]), "hub, with your response: I chose B");
    assert_eq!(
        prompted(&Snapshot::default(), &PromptFrom::Unknown, "Go on", &[]),
        "hub: Go on",
        "one a newer hub wrote"
    );
    let other = PromptFrom::ProposalResponse {
        by: Some("s-split".into()),
        proposal: "p".into(),
        revision: RevisionNumber::FIRST,
    };
    assert_eq!(
        prompted(&Snapshot::default(), &other, "See the note.", &[]),
        "hub, with a response from chat roundhouse://chat/s-split: See the note."
    );
    let brief = PromptFrom::Session { session: "s-split".into() };
    assert_eq!(
        prompted(&Snapshot::default(), &brief, "Move it", &[]),
        "chat roundhouse://chat/s-split: Move it",
        "by the chat's link"
    );
}

#[test]
fn a_follows_news_is_printed_in_the_apps_words_or_as_the_hub_wrote_it_where_this_build_doesnt_know_it() {
    let numbered = PullRequestNumber::try_from(12).unwrap();
    let failed = FollowNews::ChecksFailed { pull_request: numbered, checks: vec!["lint".into()] };
    let from = |news| PromptFrom::Follow { follow: "f".into(), news };
    let told = "#12's checks failed: lint (follow f).";

    assert_eq!(prompted(&Snapshot::default(), &from(failed), told, &[]), "hub: Checks failed #12: lint");
    let stopped = FollowNews::StoppedByPerson { pull_requests: vec![numbered], workspace: None };
    let ended = "The person stopped following #12, which ended follow f.";
    assert_eq!(
        prompted(&Snapshot::default(), &from(stopped), ended, &[]),
        "hub: Stopped following #12 \u{b7}\u{a0}by you"
    );
    assert_eq!(prompted(&Snapshot::default(), &from(FollowNews::Unknown), "Something new", &[]), "hub: Something new");
}

#[test]
fn a_start_names_and_links_the_chat_it_reached() {
    use protocol::model::{Record, SetupStatus, Title};

    let mut records = client_core::records::HubRecords::default();
    let mut chat = fixtures::session("s");
    chat.title = Some(Title::typed("Fix JSON parsing").unwrap());
    records.apply_record(Record::Session(chat));
    let news = FollowNews::PromptTaken {
        chat_follow_id: None,
        workspace: "w".into(),
        session: "s".into(),
        setup: SetupStatus::Succeeded,
    };
    let from = PromptFrom::Follow { follow: "f".into(), news };

    assert_eq!(
        prompted(&records.snapshot(), &from, "{}", &[]),
        "hub: Prompt sent Fix JSON parsing (roundhouse://chat/s)"
    );
    assert_eq!(prompted(&Snapshot::default(), &from, "{}", &[]), "hub: Prompt sent roundhouse://chat/s");
    let sent = PromptFrom::Session { session: "s".into() };
    assert_eq!(
        prompted(&records.snapshot(), &sent, "Continue", &[]),
        "chat Fix JSON parsing (roundhouse://chat/s): Continue"
    );
}
