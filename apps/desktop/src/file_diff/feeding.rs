//! The rows are laid out on the main thread, as they're quick to lay out, and the lines for them are made off it,
//! since a whole file can be long. Only the newest lines show.

use std::mem::take;
use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, Styled as _, TestSupportExt as _, Window, div,
};

use super::draw::gutter;
use super::feed::{feed, highest};
use super::layout::{self, Band, Note, Old, Row, Shape};
use super::opened::Opened;
use super::sides::Extent;
use super::{DiffView, FileDiff};

/// The file and the view lines were made for.
struct FedFor {
    path: SharedString,
    view: DiffView,
}

impl FileDiff {
    /// The rows, laid out again if anything they're laid out from has changed, when their lines are fed again.
    pub(super) fn rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Arc<[Row]> {
        if !take(&mut self.stale) {
            return self.rows.clone();
        }
        let Some(shown) = &self.shown else { return Arc::from([]) };
        let (view, notes, commit) = (self.view(cx), self.notes(cx), self.review.read(cx).base_commit().cloned());
        let none = Opened::default();
        let opened = self.path.as_ref().and_then(|path| self.opened.get(path)).unwrap_or(&none);
        let known = shown.sides.known().unwrap_or_default();
        let old = match shown.sides.extent {
            Extent::Hunks => Old::Hunks,
            Extent::Whole(lines) => Old::Whole(lines),
            Extent::InPart(lines) => Old::InPart { lines, known: &known },
        };
        let shape = Shape {
            file: &shown.file,
            old,
            opened,
            commit: commit.as_ref(),
            split: view.split(),
            everything: view.everything(),
            notes: &notes,
        };
        let laid = layout::rows(&shape);
        let rows: Arc<[Row]> = laid.rows.into();
        self.rows = rows.clone();
        self.read_lines(&laid.missing);
        self.feed_lines(rows.clone(), window, cx);
        rows
    }

    /// One being edited shows only as it's being written.
    pub(super) fn notes(&self, cx: &App) -> Vec<Note> {
        let Some(path) = self.path.as_ref() else { return Vec::new() };
        let editing = self.draft.as_ref().and_then(|draft| draft.editing.as_ref());
        let comments =
            self.review.read(cx).comments.iter().filter(|c| c.path == path.as_ref() && editing != Some(&c.id));
        let mut notes: Vec<Note> =
            comments.map(|c| Note { side: c.side, line: c.line, row: Band::Comment(c.id.clone()) }).collect();
        if let Some(draft) = self.draft.as_ref().filter(|draft| &draft.position.path == path) {
            notes.push(Note { side: draft.position.side, line: draft.position.line, row: Band::Draft });
        }
        notes
    }

    /// The line a comment is being written on stays marked. The lines are for the file and the view they're made
    /// for, and go in only while those still show.
    fn feed_lines(&mut self, rows: Arc<[Row]>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(shown), Some(path)) = (&self.shown, self.path.clone()) else { return };
        let fed_for = FedFor { path, view: self.view(cx) };
        let (sides, split) = (shown.sides.clone(), fed_for.view.split());
        let highest = highest(&shown.file, shown.sides.extent.lines());
        let written = self.draft.as_ref().filter(|draft| self.path.as_ref() == Some(&draft.position.path));
        let marked = written.map(|draft| (draft.position.side, draft.position.line));
        let gutter = gutter(window);
        let fed = cx.background_spawn(async move { feed(&rows, &sides, split, marked, (highest, gutter)) });
        self.feeding = Some(cx.spawn_in(window, async move |this, cx| {
            let fed = fed.await;
            let _ = this.update_in(cx, |t, window, cx| {
                t.feeding = None;
                if t.shows(&fed_for, cx) {
                    t.put_lines(fed, window, cx);
                }
            });
        }));
    }

    /// Whether `fed_for` is what shows, so lines made for it can go in.
    fn shows(&self, fed_for: &FedFor, cx: &App) -> bool {
        self.path.as_ref() == Some(&fed_for.path) && self.view(cx) == fed_for.view
    }

    pub(super) fn lines(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.rows(window, cx);
        if self.shown.is_none() {
            return div().into_any_element();
        }
        if rows.is_empty() {
            return look::nothing_to_show("Nothing in this file's lines changed").into_any_element();
        }
        // Named, so a test can scroll it.
        div()
            .id("diff-lines")
            .test_support()
            .size_full()
            // A file shown afresh shows none of the one before while its lines are made.
            .children(self.viewer.clone().filter(|_| !self.fresh))
            .into_any_element()
    }
}
