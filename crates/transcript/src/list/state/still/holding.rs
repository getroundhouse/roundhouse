use super::super::{Keeping, State};
use crate::list::layout::Anchor;

impl State {
    /// Keeps the row where it is in the window, if it's in sight, so what was clicked stays under the pointer to click
    /// again. So opening something in the latest row leaves the session's end out of sight, as if someone had scrolled
    /// away from it.
    ///
    /// Closing something while the list keeps to its latest row leaves it doing so, since the rows come down to put the
    /// end back at the window's bottom either way, and holding the row would only stop the list following what arrives
    /// before the next frame.
    pub(in crate::list) fn keep_still(&mut self, row: usize, open: bool) {
        if !open && matches!(self.keeping, Keeping::Latest) {
            return;
        }
        let top = self.heights.above(row) - self.heights.above(self.top.row) - self.top.offset;
        if row >= self.top.row && top < self.tall() {
            self.anchor = Some(Anchor { row, top });
            self.keeping = Keeping::Place;
        }
    }
}
