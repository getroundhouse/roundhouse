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
use super::view::WholeFile;
use super::{DiffView, FileDiff};
use crate::shared_choice::chosen;

/// The file and the view lines were made for.
struct FedFor {
    path: SharedString,
    view: DiffView,
    whole: WholeFile,
}

impl FileDiff {
    /// The rows, laid out again if anything they're laid out from has changed, when their lines are fed again.
    pub(super) fn rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Arc<[Row]> {
        if !self.comparison.needs_layout() {
            return self.rows.clone();
        }
        let (Some(shown), Some(path)) = (&self.comparison.shown, self.path.clone()) else { return Arc::from([]) };
        if let Some(line) = self.near
            && let Some(old) = shown.file.unchanged(u32::MAX).iter().find_map(|gap| gap.to_old(line.get()))
        {
            let commit = self.review.read(cx).base_commit();
            self.opened
                .entry(path.clone())
                .or_default()
                .open(commit, old.saturating_sub(3).max(1)..old.saturating_add(4));
        }
        let none = Opened::default();
        let opened = self.opened.get(&path).unwrap_or(&none);
        let fed_for = FedFor { path, view: self.view(cx), whole: chosen(cx) };
        let format = if fed_for.view.split() { Format::Split } else { Format::Unified };
        let written = self.draft.as_ref().filter(|draft| self.path.as_ref() == Some(&draft.position.path));
        let marked =
            written.filter(|d| d.position.range.is_none()).map(|draft| (draft.position.side, draft.position.line));
        // The base can finish loading while these lines are being built. Only a layout made with it can tell
        // whether a link to a line outside the patch needs to settle for a nearby line.
        let settled = self.comparison.is_ready();
        let (rows, building) = shown.layout(opened, format, fed_for.whole.0, &self.notes(cx), marked, gutter(window));
        self.rows = rows.clone();
        let fed = cx.background_spawn(building);
        self.feeding = Some(cx.spawn_in(window, async move |this, cx| {
            let fed = fed.await;
            let _ = this.update_in(cx, |t, window, cx| {
                t.feeding = None;
                if t.shows(&fed_for, cx) {
                    t.put_lines(fed, settled, window, cx);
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
        let mut notes: Vec<Note> = comments
            .map(|c| Note { side: c.side, line: c.line, range: c.range, row: Band::Comment(c.id.clone()) })
            .collect();
        if let Some(draft) = self.draft.as_ref().filter(|draft| &draft.position.path == path) {
            notes.push(Note {
                side: draft.position.side,
                line: draft.position.line,
                range: draft.position.range,
                row: Band::Draft,
            });
        }
        notes
    }

    /// Whether `fed_for` is what shows, so lines made for it can go in.
    fn shows(&self, fed_for: &FedFor, cx: &App) -> bool {
        self.path.as_ref() == Some(&fed_for.path)
            && self.view(cx) == fed_for.view
            && chosen::<WholeFile>(cx) == fed_for.whole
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
            .capture_key_down(cx.listener(Self::cancel_drag))
            .child(Self::observe_drag(cx))
            .test_support()
            .size_full()
            // A file shown afresh shows none of the one before while its lines are made.
            .children(self.viewer.clone().filter(|_| !self.fresh))
            .into_any_element()
    }
}
