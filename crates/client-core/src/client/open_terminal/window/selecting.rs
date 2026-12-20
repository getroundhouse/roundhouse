use protocol::terminal::{Bounds, RowNumber, TerminalPoint, TerminalRange};

/// In cells from the top left of what shows, so half a column in is 0.5. It's outside them while a drag goes past an
/// edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub col: f32,
    pub row: f32,
}

/// A first click selects from its cell, a second the word there, and a third the line, as the platform counts a run
/// of clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectBy {
    Cells,
    Words,
    Lines,
}

/// How far a drag has to cover a cell at either end before it's taken in, in thousandths, as in Ghostty.
const TAKEN_IN_FROM: u32 = 600;

/// Which press or drag asked for a word's or a line's ends, so an answer to one that a later one has passed is dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::client::open_terminal) struct Step(u64);

#[derive(Debug)]
struct Press {
    at: TerminalPoint,
    /// In thousandths.
    across: u32,
    by: SelectBy,
    step: Step,
    /// The ends of the word or line pressed, once they've come.
    pressed: Option<TerminalRange>,
    /// The newest drag that asked for the ends at it, and where it was.
    dragged: Option<(Step, TerminalPoint)>,
    down: bool,
    coming: Option<Step>,
}

#[derive(Debug, Default)]
pub(super) struct Selecting {
    /// The end the press began from first, which may come after the other.
    selected: Option<(TerminalPoint, TerminalPoint)>,
    /// A fit ends a drag, but keeps how the person made the selection.
    all: bool,
    press: Option<Press>,
    steps: u64,
}

impl Selecting {
    pub(super) fn range(&self) -> Option<TerminalRange> {
        let (start, end) = self.selected?;
        let (from, to) = if end < start { (end, start) } else { (start, end) };
        Some(TerminalRange { from, to })
    }

    /// Select All covers what is still highlighted at Copy, ending where the selection originally ended.
    /// A drag or a word keeps its exact coordinates so the hub can refuse a partial copy.
    pub(super) fn for_copy(&self, first: RowNumber) -> Option<TerminalRange> {
        let mut range = self.range()?;
        if self.all && range.from.row < first {
            range.from = TerminalPoint { row: first, col: 0 };
            if range.from > range.to {
                return None;
            }
        }
        Some(range)
    }

    pub(super) fn cells(&self, number: RowNumber, cols: u16) -> Option<(u16, u16)> {
        let TerminalRange { from, to } = self.range()?;
        if number < from.row || number > to.row {
            return None;
        }
        let first = if number == from.row { from.col } else { 0 };
        let last = if number == to.row { to.col } else { cols.saturating_sub(1) };
        Some((first, last))
    }

    pub(super) fn clear(&mut self) {
        self.selected = None;
        self.all = false;
        self.press = None;
    }

    pub(super) fn all(&mut self, range: TerminalRange) {
        self.press = None;
        self.selected = Some((range.from, range.to));
        self.all = true;
    }

    /// Where a new size put its ends. A drag under way stops, keeping what it had.
    pub(super) fn moved(&mut self, from: Option<TerminalPoint>, to: Option<TerminalPoint>) {
        self.press = None;
        self.selected = from.zip(to);
    }

    fn step(&mut self) -> Step {
        self.steps += 1;
        Step(self.steps)
    }

    pub(super) fn press(&mut self, at: TerminalPoint, across: u32, by: SelectBy) -> Option<(Bounds, Step)> {
        let step = self.step();
        self.selected = None;
        self.all = false;
        let (asks, coming) = match by {
            SelectBy::Cells => (None, None),
            SelectBy::Words => (Some((Bounds::Word, step)), Some(step)),
            SelectBy::Lines => (Some((Bounds::Line, step)), Some(step)),
        };
        self.press = Some(Press { at, across, by, step, pressed: None, dragged: None, down: true, coming });
        asks
    }

    /// Drags a press that's held to `at`, in a terminal `cols` wide whose screen ends before `end`.
    pub(super) fn drag(&mut self, at: TerminalPoint, across: u32, cols: u16, end: RowNumber) -> Option<(Bounds, Step)> {
        let step = self.step();
        let press = self.press.as_mut().filter(|press| press.down)?;
        match press.by {
            SelectBy::Cells => {
                self.selected = by_cells(press, at, across, cols, end);
                None
            }
            SelectBy::Words | SelectBy::Lines => {
                press.dragged = Some((step, at));
                press.coming = Some(step);
                Some((if press.by == SelectBy::Words { Bounds::Word } else { Bounds::Line }, step))
            }
        }
    }

    pub(super) fn coming(&self) -> bool {
        self.press.as_ref().is_some_and(|press| press.coming.is_some())
    }

    /// Stops waiting for the press's ends, as when the ask failed or the connection went. What's selected stays.
    pub(super) fn not_coming(&mut self) {
        if let Some(press) = &mut self.press {
            press.coming = None;
        }
    }

    pub(super) fn release(&mut self) {
        if let Some(press) = &mut self.press {
            press.down = false;
        }
    }

    /// Returns whether what's selected changed.
    pub(super) fn bounds(&mut self, step: Step, range: Option<TerminalRange>) -> bool {
        let Some(press) = &mut self.press else { return false };
        if press.coming == Some(step) {
            press.coming = None;
        }
        if step == press.step {
            press.pressed = range;
            self.selected = range.map(|range| (range.from, range.to));
            return true;
        }
        let (Some((dragged, at)), Some(pressed), Some(current)) = (press.dragged, press.pressed, range) else {
            return false;
        };
        if dragged != step {
            return false;
        }
        // Ghostty's word or line drag: from the one pressed on to the one under the pointer, whichever way it went.
        self.selected = Some(if at < press.at { (pressed.to, current.from) } else { (pressed.from, current.to) });
        true
    }
}

/// The ends of a selection by cells, as Ghostty's `dragSelection` has them.
fn by_cells(
    press: &Press,
    at: TerminalPoint,
    across: u32,
    cols: u16,
    end: RowNumber,
) -> Option<(TerminalPoint, TerminalPoint)> {
    let same = at == press.at;
    let backwards = if same { across < press.across } else { at < press.at };
    let take_pressed = if backwards { press.across >= TAKEN_IN_FROM } else { press.across < TAKEN_IN_FROM };
    let take_under = if backwards { across < TAKEN_IN_FROM } else { across >= TAKEN_IN_FROM };
    let start = match (take_pressed, backwards) {
        (true, _) => press.at,
        (false, true) => before(press.at, cols).unwrap_or(press.at),
        (false, false) => after(press.at, cols, end).unwrap_or(press.at),
    };
    let finish = match (take_under, backwards) {
        (true, _) => at,
        (false, true) => after(at, cols, end).unwrap_or(at),
        (false, false) => before(at, cols).unwrap_or(at),
    };
    let none = (!take_pressed && (same || finish == press.at)) || (!take_under && start == at);
    (!none).then_some((start, finish))
}

fn before(at: TerminalPoint, cols: u16) -> Option<TerminalPoint> {
    if at.col > 0 {
        return Some(TerminalPoint { col: at.col - 1, ..at });
    }
    let row = at.row.get().checked_sub(1)?;
    Some(TerminalPoint { row: RowNumber::new(row), col: cols.saturating_sub(1) })
}

fn after(at: TerminalPoint, cols: u16, end: RowNumber) -> Option<TerminalPoint> {
    if at.col + 1 < cols {
        return Some(TerminalPoint { col: at.col + 1, ..at });
    }
    let row = at.row.plus(1);
    (row < end).then_some(TerminalPoint { row, col: 0 })
}
