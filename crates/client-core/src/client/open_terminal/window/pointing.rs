use protocol::terminal::{Numbering, RowNumber, TerminalPoint, TerminalRange};

use super::selecting::{Pointer, SelectBy};
use super::viewing::{Ask, Window};

impl Window {
    /// The nearest cell while the pointer is past an edge, and how far across its cell it is, in thousandths.
    fn under(&self, at: Pointer) -> Option<(TerminalPoint, u32)> {
        if self.waiting() {
            return None;
        }
        let (top, screen) = (self.top()?, self.rows.screen.as_ref()?);
        let col = nearest(at.col, screen.size.cols);
        let row = top.plus(u64::from(nearest(at.row, screen.size.rows)));
        let across =
            (at.col.clamp(0.0, f32::from(screen.size.cols)) * 1000.0).min(f32::from(screen.size.cols) * 1000.0 - 1.0);
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to the grid first")]
        let across = (across as u32) % 1000;
        Some((TerminalPoint { row, col }, across))
    }

    pub(in crate::client::open_terminal) fn press(&mut self, at: Pointer, by: SelectBy) -> Vec<Ask> {
        let (Some((point, across)), Some(screen)) = (self.under(at), &self.rows.screen) else { return Vec::new() };
        let numbering = screen.numbering;
        self.changed = true;
        self.unkept(false, true);
        self.selecting
            .press(point, across, by)
            .map(|(of, step)| Ask::Bounds { numbering, at: point, of, step })
            .into_iter()
            .collect()
    }

    pub(in crate::client::open_terminal) fn drag(&mut self, at: Pointer) -> Vec<Ask> {
        let (Some((point, across)), Some(screen)) = (self.under(at), &self.rows.screen) else { return Vec::new() };
        let (numbering, cols, end) = (screen.numbering, screen.size.cols, screen.end());
        self.changed = true;
        self.unkept(false, true);
        let bounds = self.selecting.drag(point, across, cols, end);
        bounds.map(|(of, step)| Ask::Bounds { numbering, at: point, of, step }).into_iter().collect()
    }

    pub(in crate::client::open_terminal) fn release(&mut self) {
        self.selecting.release();
    }

    pub(in crate::client::open_terminal) fn select_all(&mut self) {
        if self.waiting() {
            return;
        }
        self.unkept(false, true);
        let Some(screen) = &self.rows.screen else { return };
        let to = TerminalPoint { row: RowNumber::new(screen.end().get().saturating_sub(1)), col: screen.size.cols - 1 };
        self.selecting.all(TerminalRange { from: TerminalPoint { row: screen.first, col: 0 }, to });
        self.changed = true;
    }

    /// A copy asked while this is true waits, since a person who double-clicks and copies at once means the word.
    pub(in crate::client::open_terminal) fn selection_coming(&self) -> bool {
        self.waiting() || self.selecting.coming()
    }

    /// Wait for the fit reply to move the selection's ends, and for the first picture on a new connection
    /// to confirm the retained frame's numbering.
    pub(in crate::client::open_terminal) fn selected(&self) -> Option<(Numbering, TerminalRange)> {
        if self.connecting || self.waiting() {
            return None;
        }
        let screen = self.rows.screen.as_ref()?;
        Some((screen.numbering, self.selecting.for_copy(screen.first)?))
    }
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to the cells there are first")]
fn nearest(at: f32, cells: u16) -> u16 {
    at.floor().clamp(0.0, f32::from(cells.saturating_sub(1))) as u16
}
