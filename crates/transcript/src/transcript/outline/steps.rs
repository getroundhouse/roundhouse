//! A step puts each line where clicking it in the list does: at the bottom of the chat, with what came before it above.
//! So a step back goes first to the line being read, if it isn't at the bottom already.
//!
//! With Shift, they go no further than the chat has loaded around what's selected, and pass over a prompt with no
//! words, since it draws no text to start at.

use std::ops::Range;

use client_core::session_log::Row;
use gpui_kit::{Context, Window};

use super::super::Transcript;
use super::super::drawing::row_of;
use super::Line;
use crate::list::Reading;
use crate::selection::Way;
use crate::step_keys::Steps;
use crate::stops::stop_beside;
use crate::texts::{Of, TextAt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// The line in this row, to the bottom.
    To(usize),
    End,
}

/// The prompts in the run of rows `loaded` around it that have words. The list's `tail`, its last row, draws what's
/// past the log's rows, such as a reply still coming in, so it goes with the run that reaches it.
pub(super) fn selecting_stops(lines: &[Line], loaded: &[Range<usize>], tail: usize, row: usize) -> Vec<usize> {
    let around = |run: &&Range<usize>| run.contains(&row) || (row == tail && run.end == tail);
    let Some(run) = loaded.iter().find(around) else { return Vec::new() };
    let has_words = |line: &&Line| line.prompt().is_some_and(|prompt| !prompt.text().is_empty());
    lines.iter().filter(|line| run.contains(&line.row)).filter(has_words).map(|line| line.row).collect()
}

pub(super) fn step(lines: &[Line], reading: Reading, way: Way) -> Option<Step> {
    let mut rows = lines.iter().map(|line| line.row);
    match (reading, way) {
        (Reading::Kept(kept), Way::Back) => rows.rfind(|row| *row < kept).map(Step::To),
        (Reading::Scrolled(bottom), Way::Back) => rows.rfind(|row| *row <= bottom).map(Step::To),
        (Reading::End, Way::Back) => rows.next_back().map(Step::To),
        (Reading::Kept(row) | Reading::Scrolled(row), Way::On) => {
            Some(rows.find(|on| *on > row).map_or(Step::End, Step::To))
        }
        (Reading::End, Way::On) => None,
    }
}

impl Transcript {
    /// What was being brought into view, such as Find's match, gives way, rather than scroll back to it after.
    pub(super) fn jump(&mut self, to: Step, cx: &mut Context<Self>) {
        self.selection.reveal().done();
        match to {
            Step::To(row) => self.list.go_to_row_at_bottom(row),
            Step::End => self.list.go_to_latest(),
        }
        cx.notify();
    }
}

impl Steps for Transcript {
    fn step(&mut self, way: Way, cx: &mut Context<Self>) {
        let lines = self.outline.read(&self.log, &self.model.borrow().proposals_by_id);
        if let Some(to) = step(&lines, self.list.reading(), way) {
            self.jump(to, cx);
        }
    }

    /// The one whose turn it's in being the one it's in.
    fn select_step(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let Some((end, within)) = self.selection.far_end() else { return };
        let Some(row) = row_of(&self.log, self.list.row_count(), end.of) else { return };
        let lines = self.outline.read(&self.log, &self.model.borrow().proposals_by_id);
        let tail = self.list.row_count().saturating_sub(1);
        let prompts = selecting_stops(&lines, &self.log.loaded_rows(), tail, row);
        // A prompt's text is drawn in its row, by that row's event, which is loaded.
        if let Some(prompt) = stop_beside(prompts, row, within, way)
            && let Row::Event(event) = self.log.row(prompt)
        {
            self.selection.move_to_start_of(TextAt::first_of(Of::Event(event.seq)), window, cx);
        }
    }
}
