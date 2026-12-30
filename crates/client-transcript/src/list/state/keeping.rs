use std::collections::HashMap;
use std::ops::Range;

use gpui_kit::{Bounds, Pixels, px};
use look::motion::Scrolling;
use protocol::client::window::{Filter, Window};
use protocol::model::Seq;

use super::super::heights::Heights;
use super::super::layout::{Anchor, Start};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub row: usize,
    pub offset: Pixels,
}

#[derive(Default)]
pub(in super::super) struct State {
    pub(in super::super) heights: Heights,
    filter: Option<Filter>,
    /// As the last frame laid it out or as something has since sent it to.
    pub(super) top: Place,
    /// How far to scroll from the current place. The next frame measures the rows it passes.
    pub(super) moved: Pixels,
    /// `None` once something has sent the list to a place, until a frame lays it out there.
    pub(super) anchor: Option<Anchor>,
    pub(super) keeping: Keeping,
    /// As of the last frame.
    pub(in super::super) viewport: Bounds<Pixels>,
    pub(in super::super) shown: Range<usize>,
    pub(in super::super) last_in_sight: usize,
    /// In order, which are the ones there's anything to measure of.
    pub(super) loaded: Vec<Range<usize>>,
    /// Only loaded rows can have up-to-date measurements.
    pub(super) measured_at: HashMap<usize, u32>,
    /// Counts the times every row's height has gone out of date at once, from 1: each width the list is drawn at, and
    /// each change that can alter any row.
    pub(super) measuring: u32,
    /// The count as of the last change that can alter any row. A height from this count or later is out of date only
    /// by the list's width.
    pub(super) altered_at: u32,
    pub(super) width_is_new: bool,
    /// Until the drag ends, the scrollbar goes only by these, so a place on its track is the same row however long the
    /// pointer rests there, as rows load under the thumb and are measured.
    pub(super) dragging: Option<Heights>,
    #[cfg(any(test, feature = "testing"))]
    pub(in super::super) rows_drawn: u64,
    #[cfg(any(test, feature = "testing"))]
    pub(in super::super) measures: std::collections::HashMap<usize, Vec<Pixels>>,
}

impl State {
    pub(in super::super) fn new() -> Self {
        Self { keeping: Keeping::Latest, measuring: 1, altered_at: 1, ..Self::default() }
    }

    pub(in super::super) fn set_log(&mut self, log: &client_core::transcript_log::TranscriptLog) {
        // A stretch of unloaded history measured at zero can reappear under another filter.
        let filter = log.window().map(Window::filter);
        if self.filter != filter {
            self.filter = filter;
            self.heights = Heights::default();
            self.measured_at.clear();
        }
        let mut loaded = log.loaded_rows();
        loaded.push(log.row_count()..log.row_count() + 1);
        self.set_rows(log.row_count() + 1, loaded);
        // Row zero also draws the top inset and the subagent's heading.
        self.heights.hide(log.empty_rows().map(|gap| gap.start.max(1)..gap.end));
    }

    /// Unloaded rows keep their heights as estimates. The final row draws the live tail,
    /// which moves to a new row whenever the chat grows.
    pub(in super::super) fn set_rows(&mut self, rows: usize, loaded: Vec<Range<usize>>) {
        if let Some(last) = self.heights.rows().checked_sub(1).filter(|_| rows > self.heights.rows()) {
            self.heights.forget(last);
            self.out_of_date(last..last + 1);
        }
        self.heights.set_rows(rows);

        self.anchor = self.anchor.filter(|anchor| anchor.row < rows);
        let loaded = joined(loaded);
        if same_pages(&self.loaded, &loaded) {
            self.measured_at.retain(|row, _| loaded.iter().any(|run| run.contains(row)));
        } else {
            self.all_out_of_date();
            self.measured_at.clear();
        }
        self.loaded = loaded;
    }

    pub(in super::super) fn tall(&self) -> Pixels {
        self.viewport.size.height
    }

    pub(in super::super) fn furthest(&self) -> Pixels {
        (self.heights.total() - self.tall()).max(px(0.0))
    }

    pub(in super::super) fn top(&self) -> Place {
        self.top
    }

    pub(in super::super) fn is_scrolled_up(&self) -> bool {
        self.furthest() > px(0.0) && !self.is_following()
    }

    pub(super) fn is_following(&self) -> bool {
        matches!(self.keeping, Keeping::Latest)
    }

    pub(in super::super) fn go_to_latest(&mut self) {
        self.keeping = Keeping::Latest;
    }

    pub(in super::super) fn scrolled(&self) -> Pixels {
        if self.is_following() {
            return self.furthest();
        }
        self.down(&self.heights).clamp(px(0.0), self.furthest())
    }

    pub(super) fn down(&self, heights: &Heights) -> Pixels {
        heights.above(self.top.row) + self.top.offset + self.moved
    }

    /// Positive to bring earlier rows down into view. On its way down to the latest row, it stops there and goes by the
    /// wheel.
    pub(in super::super) fn scroll_by(&mut self, turned: Pixels) {
        match self.keeping {
            // There's nothing further down.
            Keeping::Latest if turned <= px(0.0) => return,
            // From where keeping to the latest row had it.
            Keeping::Latest => self.go_to(self.furthest()),
            Keeping::Place | Keeping::Held | Keeping::ToLatest(_) | Keeping::AtBottom { .. } => {}
        }
        self.keeping = Keeping::Place;
        self.moved -= turned;
    }

    /// Goes to `down` from the list's top, by what its rows are known and guessed to come to.
    pub(super) fn go_to(&mut self, down: Pixels) {
        let (row, offset) = self.heights.row_at(down.clamp(px(0.0), self.furthest()));
        self.send_to(Place { row, offset });
    }

    pub(in super::super) fn hold_at(&mut self, row: usize) {
        self.go_to_row(row);
        self.keeping = Keeping::Held;
    }

    pub(in super::super) fn is_holding(&self) -> bool {
        matches!(self.keeping, Keeping::Held)
    }

    pub(in super::super) fn let_go(&mut self) {
        if self.is_holding() {
            self.keeping = Keeping::Place;
        }
    }

    pub(in super::super) fn go_to_row(&mut self, row: usize) {
        self.go_to_row_with_margin(row, px(0.0));
    }

    pub(in super::super) fn go_to_row_with_margin(&mut self, row: usize, margin: Pixels) {
        if row < self.heights.rows() {
            self.send_to(Place { row, offset: px(0.0) });
            self.moved = -margin;
            self.keeping = Keeping::Place;
        }
    }

    /// Shows `row` at the list's bottom until something else moves the list. The rows above it that load or are
    /// measured meanwhile grow up, and leave it where it is.
    pub(in super::super) fn go_to_row_at_bottom(&mut self, row: usize) {
        self.at_bottom(row, None);
    }

    pub(in super::super) fn at_bottom(&mut self, row: usize, prompt: Option<Seq>) {
        if row < self.heights.rows() {
            // The top where the heights known and guessed put it, until a frame lays the rows out, for whatever
            // reads it or moves the list from it before then. A row taller than the window is at its top.
            let (start, end) = (self.heights.above(row), self.heights.above(row + 1));
            self.go_to((end - self.tall()).min(start));
            self.keeping = Keeping::AtBottom { row, prompt };
        }
    }

    /// Only a jump to a prompt that could move keeps its identity. Scrolling or
    /// another jump replaces the placement and gives up that target with it.
    pub(in super::super) fn follow_prompt(&mut self, locate: impl FnOnce(Seq) -> Option<usize>) {
        if let Keeping::AtBottom { row, prompt: Some(seq) } = self.keeping {
            match locate(seq) {
                Some(now) if now != row => self.at_bottom(now, Some(seq)),
                Some(_) => {}
                None => self.keeping = Keeping::Place,
            }
        }
    }

    /// Where the chat is being read, for the outline's prompt being read and a step between prompts: the row it's
    /// keeping at the window's bottom, from as soon as something sends it there, or else its end while nobody has
    /// scrolled away from it, or else the last row in the window in the last frame.
    pub(in super::super) fn reading(&self) -> Reading {
        match self.kept_at_bottom() {
            Some(row) => Reading::Kept(row),
            None if !self.is_scrolled_up() => Reading::End,
            None => Reading::Scrolled(self.last_in_sight),
        }
    }

    pub(in super::super) fn kept_at_bottom(&self) -> Option<usize> {
        match self.keeping {
            Keeping::AtBottom { row, .. } => Some(row),
            Keeping::Latest | Keeping::Place | Keeping::Held | Keeping::ToLatest(_) => None,
        }
    }

    /// The next frame lays the rows out from it and chooses which to keep where it is.
    pub(super) fn send_to(&mut self, top: Place) {
        (self.top, self.moved, self.anchor) = (top, px(0.0), None);
    }

    /// A top that's moved more than `walked` is found from what the rows are guessed to come to instead, since finding
    /// it row by row would measure every row between.
    pub(in super::super) fn lay_from(&self, walked: Pixels) -> Start {
        match self.keeping {
            Keeping::Latest => return Start::Latest,
            Keeping::AtBottom { row, .. } => return Start::AtBottom { row },
            Keeping::Place | Keeping::Held | Keeping::ToLatest(_) => {}
        }
        if self.moved.abs() <= walked {
            return match self.anchor {
                Some(at) => Start::Anchored { at, moved: self.moved },
                None => Start::Top { at: self.top, moved: self.moved },
            };
        }
        let (row, offset) = self.heights.row_at(self.down(&self.heights).max(px(0.0)));
        Start::Top { at: Place { row, offset }, moved: px(0.0) }
    }

    /// Seeing the end resumes following the latest row. While a jump loads, a short first frame
    /// can show the end before the rows leading up to it arrive.
    pub(in super::super) fn laid_out(&mut self, top: Place, anchor: Option<Anchor>, end_in_sight: bool) {
        (self.top, self.moved, self.anchor) = (top, px(0.0), anchor);
        // A queued prompt can still be the last row in the frame where the agent takes it.
        if end_in_sight && !matches!(self.keeping, Keeping::Held | Keeping::AtBottom { prompt: Some(_), .. }) {
            self.go_to_latest();
        }
    }

    /// Notes where the list is drawn, which puts every row's height out of date if it's another width than last time.
    pub(in super::super) fn drawn_at(&mut self, viewport: Bounds<Pixels>) {
        self.width_is_new = self.viewport.size.width != viewport.size.width;
        if self.width_is_new {
            self.measuring += 1;
        }
        self.viewport = viewport;
    }

    pub(in super::super) fn measured(&mut self, row: usize, height: Pixels) {
        #[cfg(any(test, feature = "testing"))]
        self.measures.entry(row).or_default().push(height);
        self.heights.measure(row, height);
        self.up_to_date(row);
    }

    /// Such as one that's gone since the list was told what's loaded. It's marked to measure again when it's back.
    pub(in super::super) fn up_to_date(&mut self, row: usize) {
        if self.is_loaded(row) {
            self.measured_at.insert(row, self.measuring);
        }
    }

    pub(in super::super) fn out_of_date(&mut self, rows: Range<usize>) {
        self.measured_at.retain(|row, _| !rows.contains(row));
    }

    pub(in super::super) fn all_out_of_date(&mut self) {
        self.measuring += 1;
        self.altered_at = self.measuring;
    }

    pub(super) fn is_loaded(&self, row: usize) -> bool {
        let run = self.loaded.partition_point(|run| run.end <= row);
        self.loaded.get(run).is_some_and(|run| run.contains(&row))
    }

    pub(super) fn is_out_of_date(&self, row: usize) -> bool {
        self.measured_at.get(&row) != Some(&self.measuring)
    }

    /// `None` unless it's been measured as the list is now and hasn't changed since, and then it's drawn to find out. A
    /// row that showed nothing at another width shows nothing at this one, since most rows show nothing and a run of
    /// them in the window would otherwise be drawn on every frame of a sidebar's slide.
    pub(in super::super) fn kept(&self, row: usize) -> Option<Pixels> {
        let measured_at = *self.measured_at.get(&row)?;
        if !self.is_loaded(row) {
            return None;
        }
        let height = self.heights.measured(row)?;
        let only_the_width_since = measured_at >= self.altered_at && height == px(0.0);
        (measured_at == self.measuring || only_the_width_since).then_some(height)
    }

    #[cfg(any(test, feature = "testing"))]
    pub(in super::super) fn loaded_rows(&self) -> usize {
        self.loaded.iter().map(ExactSizeIterator::len).sum()
    }

    /// The first row of the run of loaded rows the top is in, or of the last run above it, or the first row, if no run
    /// starts at or above the top.
    pub(in super::super) fn first_loaded(&self) -> usize {
        let top = self.top.row;
        self.loaded.iter().rev().find(|run| run.start <= top).map_or(0, |run| run.start)
    }

    /// Nearest the top of what's shown first, and at most `most`. Measured a few to a frame, they put the guesses right
    /// without holding a frame up.
    pub(in super::super) fn out_of_date_near_the_top(&self, most: usize) -> Vec<usize> {
        let far = |row: &usize| row.abs_diff(self.top.row);
        let mut rows: Vec<usize> = self
            .loaded
            .iter()
            .flat_map(|run| self.heights.visible(run.clone()))
            .flatten()
            .filter(|row| self.is_out_of_date(*row))
            .collect();
        if rows.len() > most && most > 0 {
            // Only the nearest are put in order, since a new width leaves every loaded row here.
            rows.select_nth_unstable_by_key(most - 1, far);
        }
        rows.truncate(most);
        rows.sort_by_key(far);
        rows
    }

    /// None in a frame drawn at another width than the last, only the frame after is asked for, since a sidebar sliding
    /// or a window being resized changes the width on every frame.
    pub(in super::super) fn to_measure_out_of_sight(&self, most: usize) -> (Vec<usize>, bool) {
        let most = if self.width_is_new { 0 } else { most };
        let mut rows = self.out_of_date_near_the_top(most + 1);
        let more = rows.len() > most;
        rows.truncate(most);
        (rows, more)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reading {
    /// Kept at the bottom, as a step or a click in the outline's list puts it there.
    Kept(usize),
    End,
    /// Scrolled away, with this row at the bottom.
    Scrolled(usize),
}

#[derive(Debug, Default)]
pub(super) enum Keeping {
    /// Keeps to the latest row until someone scrolls away from it, and again once they're back.
    #[default]
    Latest,
    /// Wherever someone scrolled the list or sent it, or the row someone opened or closed something in, as
    /// [`State::keep_still`] says.
    Place,
    /// Keep the place even in sight of the end, until the jump finishes or someone moves the list.
    Held,
    /// On its way down by itself, as the button back to it sends it.
    ToLatest(Scrolling),
    /// Keeps a row at the bottom, as the outline sends it to a prompt, until something else moves it.
    AtBottom { row: usize, prompt: Option<Seq> },
}

/// Each run that starts where the one before ends made one with it, such as the streaming tail's row after the recorded
/// rows, so a row added at the end only lengthens the last run.
fn joined(runs: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let mut joined: Vec<Range<usize>> = Vec::with_capacity(runs.len());
    for run in runs {
        match joined.last_mut() {
            Some(last) if last.end == run.start => last.end = run.end,
            Some(_) | None => joined.push(run),
        }
    }
    joined
}

/// Appending can slide the whole end window forward. Only the new rows need measuring.
/// On a jump, measure the new window including rows that came back into memory.
fn same_pages(was: &[Range<usize>], now: &[Range<usize>]) -> bool {
    match (was.split_last(), now.split_last()) {
        (Some((before, left)), Some((after, right))) if left == right => {
            before.start == after.start
                || (after.start > before.start && after.start < before.end && after.end > before.end)
        }
        (None, None) => true,
        _ => false,
    }
}
