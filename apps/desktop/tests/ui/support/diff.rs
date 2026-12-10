#![cfg(test)]

use std::cell::Cell;
use std::rc::Rc;

use client_core::fake_hub::World;
use desktop::file_diff::{FileDiff, LineAt};
use desktop::review::{Review, ReviewEvent};
use desktop::sidebar_tabs::SidebarTab;
use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::{ElementSnapshot, TestWindowExt as _};
use gpui_kit::{App, AppContext as _, Bounds, ElementId, Entity, Pixels, SharedString, TestAppContext, Window};
use protocol::model::{DiffSide, SessionStatus, WorkspaceId};

use super::{FakeHub, Ui, one_chat};

pub(crate) const BASE_COMMIT: &str = "3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5";

/// Opens Changes on a fake hub holding one workspace and one idle chat, after `setup` puts its diff on `world`.
pub(crate) fn open_on_changes(
    cx: &mut TestAppContext,
    setup: impl FnOnce(&mut World, &WorkspaceId),
) -> (FakeHub, Ui<'_>, Diff, WorkspaceId) {
    let (mut world, _) = one_chat(SessionStatus::Idle, Vec::new());
    world.accept_submissions = true;
    let workspace = world.workspaces[0].id.clone();
    setup(&mut world, &workspace);
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&workspace) && ui.pane().is_some());
    let diff = ui.open_changes();
    (fake, ui, diff, workspace)
}

#[derive(Clone)]
pub(crate) struct Diff {
    pub(crate) review: Entity<Review>,
    pub(crate) file: Entity<FileDiff>,
}

/// The changes, or all the files where there are none.
pub(crate) fn sidebar_loaded(pane: &WorkspacePane, cx: &App) -> bool {
    pane.diff.as_ref().is_some_and(|diff| match pane.sidebar_tab() {
        Some(SidebarTab::Changes) => true,
        Some(SidebarTab::AllFiles) => diff.all_files.read(cx).is_listed(),
        None => false,
    })
}

impl Ui<'_> {
    /// It does in every workspace or none.
    pub(crate) fn changes_open(&self) -> bool {
        self.cx.read_entity(&self.pane().unwrap(), WorkspacePane::changes_open)
    }

    /// It's open from the start, so what's changed since needs loading again to show, as hiding and showing it does.
    pub(crate) fn open_changes(&mut self) -> Diff {
        let pane = self.pane().unwrap();
        if self.changes_open() {
            self.click("toggle-diff");
        }
        let before = self.cx.read_entity(&pane, |p, _| p.diff.as_ref().map(|diff| diff.review.clone()));
        let loaded = Rc::new(Cell::new(false));
        let _watching = before.as_ref().map(|review| {
            let loaded = loaded.clone();
            self.cx.update(|cx| {
                cx.subscribe(review, move |_, event: &ReviewEvent, _| {
                    if matches!(event, ReviewEvent::Loaded) {
                        loaded.set(true);
                    }
                })
            })
        });

        self.click("toggle-diff");

        self.wait("the diff", |ui| ui.cx.read_entity(&pane, |p, _| p.diff.is_some()));
        let diff = self.cx.read_entity(&pane, |p, _| {
            p.diff.as_ref().map(|diff| Diff { review: diff.review.clone(), file: diff.file.clone() })
        });
        let diff = diff.unwrap();
        // While the hub keeps the changed files current, Changes lists its summary of them, and nothing reads the whole
        // diff.
        let summarized = |ui: &Ui| ui.cx.read_entity(&diff.review, |r, _| r.listing().is_some());
        match before {
            Some(_) => self.wait("the diff to load again", |ui| loaded.get() || summarized(ui)),
            None => self.wait("the diff to load", |ui| ui.cx.read_entity(&diff.review, |r, _| r.listing().is_some())),
        }
        diff
    }

    /// Opens the diff of `path` from Changes, and waits for it to be ready, or for a file that isn't text, to start
    /// comparing its sides.
    pub(crate) fn open_diff_of(&mut self, diff: &Diff, path: &str) {
        // Listed once the summary of the changes has it.
        let row = SharedString::from(format!("file-{path}"));
        self.wait("its row in Changes", |ui| ui.has(row.clone()));
        self.click(row);
        self.wait("the file tab to show it", |ui| {
            ui.cx.read_entity(&diff.file, |view, cx| {
                view.file(cx).is_some_and(|file| file.path() == path && (file.is_binary() || view.is_ready()))
            })
        });
    }

    /// Unticks Wrap lines in the menu of the bar over a file's lines or a diff's, or ticks it again.
    pub(crate) fn switch_wrap_lines(&mut self) {
        self.click("view-options");
        self.click_menu_item("Wrap lines");
    }

    /// Starts a comment on `line` of `path`'s new side, as that line's add button would.
    pub(crate) fn start_comment(&mut self, diff: &Diff, path: &str, line: u32) {
        let position = LineAt { path: path.into(), side: DiffSide::New, line };
        self.cx
            .update_window(self.handle, |_, window, cx| {
                diff.file.update(cx, |f, cx| f.start_comment(position, window, cx));
            })
            .unwrap();
        self.frame();
    }

    /// Where the button that adds a comment to `line` is in `column`, the old side or the new, side by side, or
    /// where the only one is. Both sides' buttons on a line both sides have add one to the new side's, so they have
    /// its id.
    pub(crate) fn add_button(&mut self, column: usize, side: &str, line: u32) -> Bounds<Pixels> {
        self.frame();
        let id = ElementId::Name(format!("add-comment-{side}-{line}").into());
        let all = |window: &mut Window| window.find_all(id).iter().map(ElementSnapshot::bounds).collect();
        let mut found: Vec<Bounds<Pixels>> = self.cx.update_window(self.handle, |_, window, _| all(window)).unwrap();
        found.sort_by_key(Bounds::left);
        found[column.min(found.len() - 1)]
    }

    pub(crate) fn comments(&self, diff: &Diff) -> Vec<protocol::model::DiffComment> {
        self.cx.read_entity(&diff.review, |r, _| r.comments.clone())
    }
}
