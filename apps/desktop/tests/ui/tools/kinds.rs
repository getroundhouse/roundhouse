//! What a kind of call says on its line, where nothing nearer the code that draws it can say.

use super::opening::open_on_a_turn;
use crate::support::Ui;
use client_core::fake_hub::events::{typed_call, typed_result};
use gpui_kit::TestAppContext;
use protocol::capability::calls::call::{FilePatch, Patch, PatchChange, PatchHunk, Search, Shows};
use protocol::capability::calls::output::Found;
use protocol::capability::calls::{Call, CallOutput};
use protocol::event::{HunkLine, LineMark};

/// How many calls' lines are labelled `line`, rather than anything else in the window with that label.
fn calls_saying(ui: &mut Ui<'_>, line: &str) -> usize {
    ui.labelled(line).iter().filter(|found| found.expanded().is_some()).count()
}

#[spec_link::spec("chats/tool-calls/file-calls.md", "on-its-line")]
#[gpui_kit::test]
fn a_patch_says_how_many_files_it_changed_or_what_it_did_to_its_one(cx: &mut TestAppContext) {
    let file = |path: &str, change| FilePatch { path: path.into(), change };
    let added = |path: &str| file(path, PatchChange::Add { content: "fn go() {}\n".into() });
    let line = HunkLine { mark: LineMark::Added, text: "fn stop() {}".into() };
    let changed = PatchChange::Update { move_to: None, hunks: vec![PatchHunk { after: None, lines: vec![line] }] };
    let moved = PatchChange::Update { move_to: Some("src/yard/sidings.rs".into()), hunks: Vec::new() };
    let patches = [
        vec![added("src/signal.rs"), added("src/depot.rs")],
        vec![added("src/points.rs")],
        vec![file("src/lever.rs", changed)],
        vec![file("src/sidings.rs", moved)],
        vec![file("src/yard.rs", PatchChange::Delete)],
    ];
    let calls = patches
        .into_iter()
        .enumerate()
        .map(|(n, files)| typed_call(&format!("msg-{n}"), &format!("patch-{n}"), Call::Patch(Patch { files })));

    let (_fake, mut ui) = open_on_a_turn(cx, calls.collect());

    let lines = ["Edit 2 files", "Write 1 line", "Edit", "Move", "Delete"];
    assert_eq!(lines.map(|line| calls_saying(&mut ui, line)), [1; 5], "{}", ui.texts_shown());
}

#[spec_link::spec("chats/tool-calls/searches.md", "on-its-line")]
#[gpui_kit::test]
fn a_search_that_only_counted_says_how_much_it_found_and_doesn_t_open(cx: &mut TestAppContext) {
    let search = Search { pattern: "Aspect::".into(), path: None, files: None, shows: Shows::Count };
    let counted = CallOutput::Found(Found::Count { matches: 12, files: 4 });
    let did = vec![typed_call("msg-1", "search-1", Call::Search(search)), typed_result("search-1", counted, false)];

    let (_fake, mut ui) = open_on_a_turn(cx, did);

    let lines = ui.labelled("Search, 12 matches in 4 files");
    assert_eq!(lines.len(), 1, "{}", ui.texts_shown());
    assert_eq!(lines[0].expanded(), None, "the count is all it sent back, so there's nothing to open it to");
}
