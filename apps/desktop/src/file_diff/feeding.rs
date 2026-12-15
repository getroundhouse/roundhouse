//! The rows are laid out on the main thread, as they're quick to lay out, and the lines for them are made off it,
//! since a whole file can be long. Only the newest lines show.

use std::sync::Arc;

use client_ui::diff::Opened;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, Styled as _, TestSupportExt as _, Window, div,
};

use super::draw::gutter;
use super::feed::Format;
use super::layout::{Band, Note, Row};
use super::{DiffView, FileDiff};

/// The file and the view lines were made for.
struct FedFor {
    path: SharedString,
    view: DiffView,
}

impl FileDiff {
    /// The rows, laid out again if anything they're laid out from has changed, when their lines are fed again.
    pub(super) fn rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Arc<[Row]> {
        if !self.comparison.needs_layout() {
            return self.rows.clone();
        }
        let (Some(shown), Some(path)) = (&self.comparison.shown, self.path.clone()) else { return Arc::from([]) };
        let none = Opened::default();
        let opened = self.opened.get(&path).unwrap_or(&none);
        let fed_for = FedFor { path, view: self.view(cx) };
        let format = if fed_for.view.split() { Format::Split } else { Format::Unified };
        let written = self.draft.as_ref().filter(|draft| self.path.as_ref() == Some(&draft.position.path));
        let marked = written.map(|draft| (draft.position.side, draft.position.line));
        let (rows, building) =
            shown.layout(opened, format, fed_for.view.everything(), &self.notes(cx), marked, gutter(window));
        self.rows = rows.clone();
        let fed = cx.background_spawn(building);
        self.feeding = Some(cx.spawn_in(window, async move |this, cx| {
            let fed = fed.await;
            let _ = this.update_in(cx, |t, window, cx| {
                t.feeding = None;
                if t.shows(&fed_for, cx) {
                    t.put_lines(fed, window, cx);
                }
            });
        }));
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

    /// Whether `fed_for` is what shows, so lines made for it can go in.
    fn shows(&self, fed_for: &FedFor, cx: &App) -> bool {
        self.path.as_ref() == Some(&fed_for.path) && self.view(cx) == fed_for.view
    }

    pub(super) fn lines(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.rows(window, cx);
        if self.comparison.shown.is_none() {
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
