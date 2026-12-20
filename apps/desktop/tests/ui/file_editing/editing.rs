#![cfg(test)]

use std::fmt::Write as _;

use code_view::TO_THE_FIRST_LINE;
use desktop::workspace_pane::WorkspacePane;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, CommitId, FileVersion, LineCounts, Observation, Observed, Rev,
    WorkspaceId,
};
use test_hub::{Asked, HangsUp, HeldList, TestHub, WorktreeTexts};

use crate::all_files::{browsing_on_a_hub_with, browsing_on_hub, shown_text, viewer};
use crate::file_lines::wait_for_the_keyboard_in_the_lines;
use crate::support::Ui;

/// The file the hub saves to, in All files' first row of files.
pub(super) const PATH: &str = "a.txt";

/// The commit the workspace's changes are from, unless a test moves it.
pub(super) const BASE: &str = "0000000";

/// `line 1` to `line {count}`, each with a line break.
pub(super) fn numbered(count: usize) -> String {
    (1..=count).fold(String::new(), |mut text, n| {
        _ = writeln!(text, "line {n}");
        text
    })
}

pub(super) struct Editing<'a> {
    pub(super) hub: TestHub,
    pub(super) ui: Ui<'a>,
    /// The workspace the window shows, which `a.txt` is opened in.
    pub(super) showing: WorkspaceId,
    /// The workspace the window doesn't show.
    pub(super) other: WorkspaceId,
    pub(super) texts: WorktreeTexts,
    pub(super) asked: Asked,
    pub(super) held: HeldList,
    /// Hangs up as the file is read, and holds back the next connection's list.
    pub(super) hangs_up: HangsUp,
    pub(super) list: HeldList,
}

/// `a.txt` holds `text` for the hub to save, and shows ready to type in, with the caret at its start.
pub(super) fn editing<'a>(cx: &'a mut TestAppContext, text: &str) -> Editing<'a> {
    let texts = WorktreeTexts::default();
    texts.write(PATH, text);
    let (hub, ui, other) = browsing_on_a_hub_with(cx, |hub| hub.set_worktree_texts(texts.clone()));
    finish_editing(hub, ui, other, texts, text)
}

// Goes at client protocol 7.
pub(super) fn editing_six<'a>(cx: &'a mut TestAppContext, text: &str) -> Editing<'a> {
    let texts = WorktreeTexts::default();
    texts.write(PATH, text);
    let (hub, ui, other) = browsing_on_hub(cx, |hub| hub.set_worktree_texts(texts.clone()), Ui::open_on_six);
    finish_editing(hub, ui, other, texts, text)
}

fn finish_editing<'a>(
    hub: TestHub,
    mut ui: Ui<'a>,
    other: WorkspaceId,
    texts: WorktreeTexts,
    text: &str,
) -> Editing<'a> {
    let asked = hub.asked();
    let held = hub.wire().held_replies.clone();
    let hangs_up = hub.wire().hangs_up_reading.clone();
    let list = hub.wire().held_list.clone();
    let showing = ui.view().selected().cloned().unwrap();
    open(&mut ui, PATH, text);
    Editing { hub, ui, showing, other, texts, asked, held, hangs_up, list }
}

pub(super) fn open(ui: &mut Ui<'_>, path: &str, text: &str) {
    ui.click(SharedString::from(format!("all-file-{path}")));
    ui.wait("the file to show", |ui| shown_text(ui).as_deref() == Some(text));
    wait_for_the_keyboard_in_the_lines(ui);
}

impl Editing<'_> {
    /// Types `typed` at the end of line `line`, counted from 1.
    pub(super) fn type_at_the_end_of(&mut self, line: usize, typed: &str) {
        self.ui.press(TO_THE_FIRST_LINE);
        for _ in 1..line {
            self.ui.press("down");
        }
        self.ui.press("end");
        self.ui.input(typed);
        self.ui.frame();
    }

    pub(super) fn saves(&self) -> usize {
        self.asked.count("workspace_file_patch")
    }

    /// How many saves reached the hub, once every call the app started has ended, so none is still on its way.
    pub(super) fn saves_made(&mut self) -> usize {
        self.ui.wait_for_commands();
        self.saves()
    }

    /// The patch the last save sent.
    pub(super) fn patch(&self) -> String {
        let asked = self.asked.last("workspace_file_patch").unwrap();
        asked["patch"].as_str().unwrap().to_string()
    }

    pub(super) fn saved(&self) -> String {
        self.texts.text(PATH).unwrap()
    }

    pub(super) fn wait_for_the_save(&mut self, what: &str, text: &str) {
        let texts = self.texts.clone();
        self.ui.wait(what, |ui| texts.text(PATH).as_deref() == Some(text) && bar_says(ui).is_none());
        assert_eq!(says(&mut self.ui), None);
    }

    pub(super) fn shown(&self) -> String {
        shown_text(&self.ui).unwrap()
    }

    /// How many times the file was read, once every call the app started has ended.
    pub(super) fn reads(&mut self) -> usize {
        self.ui.wait_for_commands();
        self.asked.count("workspace_file_read")
    }

    /// As an agent writes the file, which the hub's summary of the workspace's changes then lists as it's written.
    pub(super) fn agent_writes(&mut self, text: &str) {
        self.texts.write(PATH, text);
        self.summarized(&[(PATH, text)]);
    }

    /// The hub's summary of the changes of the workspace `a.txt` is opened in, listing each path as holding its text,
    /// which it gives the version a worker would.
    pub(super) fn summarized(&mut self, files: &[(&str, &str)]) {
        let showing = self.showing.clone();
        self.summarized_in(&showing, BASE, files);
    }

    /// Waits for the window's records to hold it, unless the window doesn't follow the workspace closely enough to
    /// have its summary, as for one it doesn't show.
    pub(super) fn summarized_in(&mut self, workspace: &WorkspaceId, base: &str, files: &[(&str, &str)]) {
        let file = |(path, text): &(&str, &str)| ChangedFile {
            path: (*path).to_string(),
            from: None,
            status: ChangeStatus::Modified,
            lines: Some(LineCounts { added: 1, removed: 1 }),
            version: Some(FileVersion::of(text.as_bytes())),
            name_not_utf8: false,
        };
        let summary = ChangeSummary::new(CommitId::from(base), files.iter().map(file).collect());
        self.observed(workspace, &Observed::Current { value: summary });
    }

    /// As the hub stops knowing what the workspace changes, as when it's moved.
    pub(super) fn not_known(&mut self) {
        let showing = self.showing.clone();
        self.observed(&showing, &Observed::NotKnown);
    }

    fn observed(&mut self, workspace: &WorkspaceId, changes: &Observed<ChangeSummary>) {
        let workspace_id = workspace.clone();
        let observation = Observation::WorkspaceChanges { workspace_id, changes: changes.clone(), rev: Rev::default() };
        self.hub.observe(observation);
        self.ui.wait("the summary taken in", |ui| {
            ui.view().records().workspace_changes(workspace).is_none_or(|held| held == changes)
        });
    }

    /// As at a turn's end, the file tab reads the file again.
    pub(super) fn read_again(&mut self) {
        let pane = self.ui.pane().unwrap();
        pane.update(self.ui.cx, WorkspacePane::shown);
        self.ui.frame();
    }
}

/// What the file's bar says of what's typed, and that it's drawn, once nothing is on its way that could change it
/// between the two.
pub(super) fn says(ui: &mut Ui<'_>) -> Option<&'static str> {
    let drawn = ui.has("file-saving");
    let says = bar_says(ui);
    assert_eq!(drawn, says.is_some(), "drawn as it says");
    says
}

/// What the bar over the lines says, while nothing typed can be saved.
pub(super) fn blocked_says(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_entity(&viewer(ui), |viewer, _| viewer.blocked_says())
}

/// The file the tab names, the file its view shows, and the files All files and Changes mark, which only ever move
/// together.
pub(super) fn where_it_is(ui: &Ui<'_>) -> [Option<String>; 4] {
    let pane = ui.pane().unwrap();
    let named = ui.cx.read_entity(&pane, |p, _| p.file_tab().map(String::from));
    let (all_files, changes) =
        ui.cx.read_entity(&pane, |p, _| p.diff.as_ref().map(|d| (d.all_files.clone(), d.changes.clone()))).unwrap();
    let viewed = ui.cx.read_entity(&viewer(ui), |v, _| v.path.as_ref().map(ToString::to_string));
    let in_all_files = ui.cx.read_entity(&all_files, |a, _| a.marked().map(String::from));
    let in_changes = ui.cx.read_entity(&changes, |c, _| c.marked().map(String::from));
    [named, viewed, in_all_files, in_changes]
}

/// Where the file tab is while `path`, opened from All files, shows in it.
pub(super) fn at(path: &str) -> [Option<String>; 4] {
    [Some(path.to_string()), Some(path.to_string()), Some(path.to_string()), None]
}

/// What the file's bar says of what's typed.
fn bar_says(ui: &Ui<'_>) -> Option<&'static str> {
    ui.cx.read_entity(&viewer(ui), |viewer, _| viewer.says_of_what_s_typed())
}
