use gpui_kit::Context;

use super::Transcript;
use crate::texts::Of;

impl Transcript {
    /// Whether the row that draws `of` shows in the window, rather than being drawn out of sight only to be measured.
    pub(crate) fn in_sight(&self, of: Of) -> bool {
        let row = match of {
            Of::Event(seq) => self.log.row_drawing(seq),
            Of::Head | Of::Tail | Of::Foot | Of::Document(_) => {
                self.list.row_count().checked_sub(1).and_then(|tail| crate::rows::list_row_of(of, tail))
            }
        };
        row.is_some_and(|row| self.list.shows(row))
    }

    /// Sets whether the transcript is shown, so the issues and pull requests it names are what the app shows of GitHub
    /// only while it is.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.references.set_shown(shown) {
            // What it draws next is what it shows.
            cx.notify();
        }
    }
}
