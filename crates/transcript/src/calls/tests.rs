use protocol::capability::calls::call::{
    CellEdit, Command as TypedCommand, CommandPart, Edit, Fetch, FilePatch, FindFiles, GenerateImage, NotebookEdit,
    Patch, PatchChange, Replace, Replaces, Runs, Search as TypedSearch, Shows, StartSubagent, ViewImage, WebSearch,
};
use protocol::capability::calls::output::{Found, FoundLine, Paths, WebResult};
use protocol::capability::calls::{Call, CallOutput};
use protocol::fixtures;
use serde_json::{Value, json};

use super::command::{Presentation, presentation};
use super::count;
use super::typed::{self, summary};

fn search(pattern: &str, path: Option<&str>) -> Call {
    Call::Search(TypedSearch { pattern: pattern.into(), path: path.map(Into::into), files: None, shows: Shows::Lines })
}

fn subagent(description: Option<&str>, prompt: &str) -> Call {
    Call::Subagent(StartSubagent {
        persona: None,
        description: description.map(Into::into),
        prompt: prompt.into(),
        model: None,
        effort: None,
        runs: Runs::Waits,
        resumes: None,
    })
}

#[test]
fn a_call_s_summary_is_the_input_that_matters_most_for_its_kind() {
    let command =
        TypedCommand { description: Some("Run the tests".into()), ..fixtures::typed_command("\ncargo test\nmore") };
    assert_eq!(summary(&Call::Command(command)).as_deref(), Some("cargo test"), "its first line with anything on it");
    let replace = Replace { old: "y".into(), new: "z".into(), replaces: Replaces::One };
    let edit = Call::Edit(Edit { path: "src/a.rs".into(), edits: vec![replace] });
    assert_eq!(summary(&edit).as_deref(), Some("src/a.rs"));
    assert_eq!(summary(&search("fn main", Some("src"))).as_deref(), Some("fn main"), "what it looks for, not where");
    let fetch = Call::Fetch(Fetch { url: "https://docs.rs/serde".into(), asking: Some("What derives?".into()) });
    assert_eq!(summary(&fetch).as_deref(), Some("https://docs.rs/serde"));
    let web =
        Call::WebSearch(WebSearch { query: "rail signals".into(), only_domains: Vec::new(), not_domains: Vec::new() });
    assert_eq!(summary(&web).as_deref(), Some("rail signals"));
    assert_eq!(summary(&Call::Advisor), None, "it takes no input");
}

#[test]
fn a_subagent_s_summary_is_what_it_s_for_or_else_what_it_was_asked() {
    assert_eq!(summary(&subagent(Some("Find the tests"), "Look for\nthe tests")).as_deref(), Some("Find the tests"));
    assert_eq!(summary(&subagent(None, "Look for\nthe tests")).as_deref(), Some("Look for"));
    assert_eq!(summary(&subagent(None, "")), None);
}

#[test]
fn any_other_tool_s_summary_is_its_usual_input_or_else_its_first() {
    let other = |tool: &str, input: Value| Call::Other { tool: tool.into(), input };
    let mcp = Call::Mcp { server: "github".into(), tool: "create_issue".into(), input: json!({ "title": "Signals" }) };
    assert_eq!(summary(&mcp).as_deref(), Some("title: \"Signals\""));
    assert_eq!(summary(&other("ToolSearch", json!({ "query": "select:Read\nmore" }))).as_deref(), Some("select:Read"));
    let described = json!({ "description": " Tidy up ", "todos": [] });
    assert_eq!(summary(&other("TodoList", described)).as_deref(), Some("Tidy up"), "what it's for says more");
    assert_eq!(summary(&other("TodoList", json!({ "todos": [] }))).as_deref(), Some("todos: []"));
    assert_eq!(summary(&other("Ping", json!({}))), None);
}

#[test]
fn a_count_says_one_or_many() {
    assert_eq!(count(1, "line", "lines"), "1 line");
    assert_eq!(count(0, "line", "lines"), "0 lines");
    assert_eq!(count(12, "match", "matches"), "12 matches");
    assert_eq!(count(1_204, "line", "lines"), "1,204 lines", "whole");
}

#[test]
fn grouping_follows_the_protocol_kind_even_for_a_tool_named_like_a_command() {
    use protocol::capability::calls::CallKind;
    let named_like_a_command = Call::Other { tool: "Bash".into(), input: json!({ "command": "ls" }) };
    assert_eq!(typed::group_kind(&named_like_a_command, false, false), Some(CallKind::Other));
    assert_eq!(typed::group_kind(&subagent(Some("Look"), "Read"), false, false), None);
    assert_eq!(typed::group_kind(&subagent(None, "Read"), false, false), Some(CallKind::Subagent));
}

#[cfg(feature = "find")]
#[test]
fn questions_plans_and_todos_are_drawn_outside_the_call_row() {
    let todos = Call::Todos(protocol::capability::output::TodoList { items: Vec::new(), note: None });
    for hidden in [Call::Questions, Call::Plan, todos] {
        assert!(crate::visible_call(&fixtures::typed_call("c", hidden)).is_none());
    }
    let named = Call::Other { tool: "ExitPlanMode".into(), input: Value::Null };
    let block = fixtures::typed_call("c", named.clone());
    assert_eq!(crate::visible_call(&block), Some(&named));
    let result = fixtures::typed_result("c", CallOutput::Words { text: "a.rs".into() }, false);
    assert!(crate::visible_call(&result).is_none());
}

fn command_doing(command: &str, parts: Vec<CommandPart>) -> Call {
    Call::Command(TypedCommand { parts, ..fixtures::typed_command(command) })
}

fn shown(call: &Call) -> Presentation<'_> {
    let Call::Command(command) = call else { panic!("expected command") };
    presentation(command, false, false)
}

#[test]
fn grouping_and_display_keep_background_and_paged_commands_as_commands() {
    use protocol::capability::calls::CallKind;
    let call = command_doing("cat a.rs", vec![CommandPart::Read { path: "a.rs".into() }]);
    let Call::Command(command) = &call else { unreachable!() };
    for (background, chunked) in [(true, false), (false, true), (true, true)] {
        assert_eq!(presentation(command, background, chunked), Presentation::Command);
        assert_eq!(typed::group_kind(&call, background, chunked), Some(CallKind::Command));
    }
    assert_eq!(typed::group_kind(&call, false, false), Some(CallKind::Read));
}

#[test]
fn a_typed_command_that_only_reads_one_file_says_which() {
    let read = |path: &str| CommandPart::Read { path: path.into() };

    assert_eq!(shown(&command_doing("sed -n 1,40p a.rs", vec![read("a.rs")])), Presentation::Read("a.rs"));
    assert_eq!(shown(&command_doing("cat a.rs a.rs", vec![read("a.rs"), read("a.rs")])), Presentation::Read("a.rs"));
    assert_eq!(
        shown(&command_doing("cat a.rs b.rs", vec![read("a.rs"), read("b.rs")])),
        Presentation::Command,
        "two files"
    );
    let listed = vec![read("a.rs"), CommandPart::List { path: None }];
    assert_eq!(shown(&command_doing("cat a.rs; ls", listed)), Presentation::Command, "more than reading");
    assert_eq!(shown(&command_doing("cat a.rs", Vec::new())), Presentation::Command, "its agent didn't say");
}

#[test]
fn a_typed_command_that_only_searches_says_how() {
    let search = |pattern: Option<&str>, path: Option<&str>| CommandPart::Search {
        pattern: pattern.map(Into::into),
        path: path.map(Into::into),
    };
    let found = Presentation::Search { pattern: "fn main", path: Some("src") };

    let searched = command_doing("rg -n 'fn main' src", vec![search(Some("fn main"), Some("src"))]);
    assert_eq!(shown(&searched), found);
    let unsaid = command_doing("rg -f patterns.txt", vec![search(None, None)]);
    assert_eq!(shown(&unsaid), Presentation::Command, "a pattern its agent didn't say");
    let twice = command_doing("rg a; rg b", vec![search(Some("a"), None), search(Some("b"), None)]);
    assert_eq!(shown(&twice), Presentation::Command, "two searches");
    let read = CommandPart::Read { path: "a.rs".into() };
    assert_eq!(
        shown(&command_doing("rg a; cat a.rs", vec![search(Some("a"), None), read])),
        Presentation::Command,
        "and a read"
    );
}

#[test]
fn a_typed_search_or_call_of_the_web_is_read_as_its_kind_and_named_in_words() {
    let searched = Call::Search(TypedSearch {
        pattern: "fn main".into(),
        path: Some("src".into()),
        files: None,
        shows: Shows::Lines,
    });
    let found = Call::FindFiles(FindFiles { pattern: "**/*.rs".into(), path: None });
    let fetched = Call::Fetch(Fetch { url: "https://example.com/a".into(), asking: Some("What's new?".into()) });
    let web = Call::WebSearch(WebSearch { query: "signals".into(), only_domains: Vec::new(), not_domains: Vec::new() });
    let said = |call| (typed::title(call), summary(call).unwrap_or_default());
    assert_eq!(said(&searched), ("Search".into(), "fn main".into()));
    assert_eq!(said(&found), ("Find files".into(), "**/*.rs".into()));
    assert_eq!(said(&fetched), ("Fetch".into(), "https://example.com/a".into()));
    assert_eq!(said(&web), ("Search the web".into(), "signals".into()));
}

#[test]
fn a_typed_call_of_a_file_is_read_as_its_kind_and_named_in_words() {
    let looked_at = Call::ViewImage(ViewImage { path: "/tmp/shot.png".into() });
    let made =
        Call::GenerateImage(GenerateImage { prompt: "A signal at caution\nin the rain".into(), from: Vec::new() });
    let making = Call::GenerateImage(GenerateImage { prompt: String::new(), from: Vec::new() });
    let notebook = Call::NotebookEdit(NotebookEdit {
        path: "plots.ipynb".into(),
        cell: None,
        source: "plot(x)".into(),
        does: CellEdit::InsertAfter,
    });
    let patch = Call::Patch(Patch {
        files: vec![
            FilePatch { path: "src/a.rs".into(), change: PatchChange::Delete },
            FilePatch { path: "src/b.rs".into(), change: PatchChange::Add { content: "b".into() } },
        ],
    });
    let said = |call| (typed::title(call), summary(call).unwrap_or_default());
    assert_eq!(said(&notebook), ("Add a cell".into(), "plots.ipynb".into()));
    assert_eq!(said(&patch), ("Edit".into(), "src/a.rs, src/b.rs".into()));
    assert_eq!(said(&looked_at), ("View an image".into(), "/tmp/shot.png".into()));
    assert_eq!(said(&made), ("Make an image".into(), "A signal at caution".into()));
    assert_eq!(summary(&making), None, "nothing said yet");
}

#[test]
fn what_a_typed_search_found_reads_as_text() {
    let line = FoundLine { path: "src/a.rs".into(), line: 3, text: "fn a() {".into() };
    let lines = CallOutput::Found(Found::Lines { lines: vec![line], truncated: false });
    let files = Paths { paths: vec!["src/a.rs".into(), "src/b.rs".into()], truncated: false };
    let page = WebResult { title: "Railway signal".into(), url: "https://example.org/signal".into(), snippet: None };
    let pages = CallOutput::WebResults { results: vec![page], summary: Some("A signal shows stop.".into()) };

    assert_eq!(typed::output(&lines), "src/a.rs:3:fn a() {");
    assert_eq!(typed::output(&CallOutput::Found(Found::Files(files))), "src/a.rs\nsrc/b.rs");
    assert_eq!(typed::output(&CallOutput::Found(Found::Count { matches: 3, files: 2 })), "3 matches in 2 files");
    assert_eq!(typed::output(&pages), "Railway signal (https://example.org/signal)\n\nA signal shows stop.");
    let words = CallOutput::WebResults { results: Vec::new(), summary: Some("Nothing matched.".into()) };
    assert_eq!(typed::output(&words), "Nothing matched.", "no pages, then what was made of none");
}

#[test]
fn an_image_reads_as_what_it_was_made_from() {
    let image = |prompt: Option<&str>| CallOutput::Image {
        image: protocol::fixtures::image("made"),
        prompt: prompt.map(Into::into),
    };

    assert_eq!(typed::output(&image(Some("A signal at caution"))), "A signal at caution");
    assert_eq!(typed::output(&image(None)), "");
}
