use gpui_kit::base::input::EditorState;
use gpui_kit::{App, Context, Entity, Window};

use super::CodeView;
use crate::finding;

impl CodeView {
    /// Opens the find bar, one over both sides, or brings the focus back to it with what's in it selected, so typing
    /// replaces it.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        finding::find(self, window, cx);
    }

    /// The match after the one shown, or before it, round from the last to the first, in the order they show in:
    /// down the lines, and on a row the old side's first. With the bar closed, it opens it.
    pub fn find_next(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        finding::find_next(self, forward, window, cx);
    }

    /// The matches stop showing, and the keyboard goes back to the lines, on the side it was on.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        finding::close_find(self, window, cx);
    }

    /// What the find bar says, while it's open.
    pub fn find_says(&self, cx: &App) -> Option<String> {
        finding::find_says(self, cx)
    }

    /// The editors looked through, left to right.
    pub(crate) fn editors(&self) -> Vec<Entity<EditorState>> {
        self.sides.iter().map(|side| side.editor.clone()).collect()
    }

    /// Keeps `rows` blank rows above the first line of every side, as many as the find bar covers, or none once it
    /// closes, leaving the lines where they are on screen.
    pub(crate) fn make_room(&mut self, rows: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.room = rows;
        let surrounding = (rows > 0).then_some(rows);
        for ix in 0..self.sides.len() {
            self.set_spacers(ix, cx);
            self.sides[ix].editor.update(cx, |editor, cx| editor.set_cursor_surrounding_lines(surrounding, window, cx));
        }
    }

    /// The side `side` leads in the next frame, as the one scrolled to show a match.
    pub(crate) fn lead_with(&self, side: usize) {
        self.layer.borrow_mut().lead = Some(side);
    }
}
