//! The line a link or an edit leads to. It's a line of the file as it is now, which an edit just changed, and no
//! summary of the changes tells of a file git ignores. So a file that shows already is read anew for it, and what's
//! read takes the place of the lines that show, unless they hold it already.

use std::num::NonZeroU32;
use std::ops::RangeInclusive;

use client_core::unsaved_edit::State;
use code_view::{CodeView, Lines};
use gpui_kit::Context;
use protocol::model::FileVersion;

use super::FileView;
use super::preview::{FilePreview, is_drawing, is_markdown};
use crate::shared_choice::chosen;

impl FileView {
    /// A link to a line shows source for this visit. Choosing Preview or Source by hand still applies to every file.
    pub fn show_linked_lines(&mut self, lines: RangeInclusive<NonZeroU32>, cx: &mut Context<Self>) {
        self.linked_lines = Some(lines);
        if self.mark_linked_lines(cx) {
            match self.typed() {
                Some(State::Saved) if !self.outside() => self.read_with(None, cx),
                // What's typed and not saved takes in what's read, as it does any other time.
                _ => self.read(cx),
            }
        }
        cx.notify();
    }

    /// The line an edit changed, in place of one an earlier link left. A file that opens as its preview shows none,
    /// since a linked line would turn it to its source, and is read all the same where it shows already.
    pub(crate) fn show_edited_line(&mut self, line: Option<NonZeroU32>, cx: &mut Context<Self>) {
        let previews = self.path().is_some_and(|path| is_markdown(path) || is_drawing(path));
        let previewed = previews && chosen::<FilePreview>(cx) == FilePreview::Preview;
        if let Some(line) = line.filter(|_| !previewed) {
            return self.show_linked_lines(line..=line, cx);
        }
        self.linked_lines = None;
        if let Some(lines) = self.contents.lines().cloned() {
            lines.update(cx, CodeView::clear_link);
            self.read(cx);
        }
        cx.notify();
    }

    /// Marks the range if the source is already loaded.
    pub(super) fn mark_linked_lines(&self, cx: &mut Context<Self>) -> bool {
        let (Some(range), Some(lines)) = (&self.linked_lines, self.contents.lines()) else { return false };
        lines.update(cx, |lines, cx| lines.show_lines(range.clone(), cx));
        true
    }

    /// Whether the lines that show stay as `read` comes anew, of `version`: where they hold it already, or hold
    /// something typed since it was asked for, whose save reads the file itself.
    pub(super) fn keeps_its_lines(&mut self, read: &Lines, version: Option<&FileVersion>, cx: &Context<Self>) -> bool {
        let Some(editing) = self.contents.editing() else { return false };
        if editing.edit.state() != State::Saved {
            return true;
        }
        if editing.lines.read(cx).text() != read.text() {
            return false;
        }
        self.following.shows(version.cloned());
        true
    }
}
