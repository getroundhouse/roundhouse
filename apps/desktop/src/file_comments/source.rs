//! The current file has one column with no folds. Its annotations are sparse, even for a long file.

use std::rc::Rc;

use client_ui::diff::feed::key_of;
use client_ui::diff::layout::Band;
use code_view::{At, Between, CodeView, Feed, Height, Rows, Tint};
use gpui_kit::{Context, Entity, FocusHandle, IntoElement as _, SharedString, Window, div};
use protocol::model::{CommentRange, DiffSide};

use super::Comments;

/// A selection can end on a deletion after crossing current lines. Show it under the last of those lines.
pub(crate) fn current_line(side: DiffSide, line: u32, range: Option<CommentRange>) -> Option<u32> {
    match range {
        Some(range) => range.new.map(|span| span.last),
        None => (side == DiffSide::New).then_some(line),
    }
}

impl Comments {
    pub(crate) fn install_file(comments: &Entity<Self>, viewer: &mut CodeView, cx: &mut Context<CodeView>) {
        Self::install(comments, viewer, cx);
        let view = comments.downgrade();
        viewer.draw_rows_with(
            Rc::new(move |key, room, window, cx| {
                let Some(comments) = view.upgrade() else { return div().into_any_element() };
                let Some(band) = comments.read(cx).file_bands.get(&key).cloned() else {
                    return div().into_any_element();
                };
                Self::card(&band, room, view.clone(), window, cx)
            }),
            cx,
        );
    }

    pub(crate) fn show_file(
        &mut self,
        source: Option<(&SharedString, &Entity<CodeView>)>,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show(source, None, focus, window, cx);
        let Some((path, viewer)) = source else { return };
        let mut feed = Feed::default();
        let mut notes = self.notes(path, cx);
        notes.retain_mut(|note| {
            let Some(line) = current_line(note.side, note.line, note.range) else { return false };
            note.line = line;
            true
        });
        notes.sort_by_key(|n| n.line);
        self.file_bands.clear();
        let count = viewer.read(cx).line_count(cx);
        for note in notes {
            let row = (note.line as usize).saturating_sub(1);
            // As in the diff, leave a comment whose line disappeared at the end.
            let at = At::Below(row.min(count.saturating_sub(1)));
            if note.row == Band::Draft && note.range.is_none() && row < count {
                feed.tints.push((row, Tint::Marked));
            }
            let key = key_of(&note.row);
            self.file_bands.insert(key, note.row);
            feed.between.push(Between { at, rows: Rows::Drawn { key, height: Height::Content } });
        }
        viewer.update(cx, |view, cx| view.annotate(feed, cx));
        self.reveal_comment(cx);
    }
}
