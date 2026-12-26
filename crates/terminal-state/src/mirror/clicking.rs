//! Only tests use these, to check the ends the worker finds and the text it gives against what a click in Ghostty
//! itself would select and copy.

use libghostty_vt::fmt::{Format, Formatter};
use libghostty_vt::point::{Coordinate, Point};
use libghostty_vt::selection::gesture::{Behavior, Behaviors, Gesture, PressEvent};

use super::Mirror;

/// How many of Ghostty's units of position a cell is, each way, which its gesture takes a cell's size in.
const CELL: f64 = 1000.0;

impl Mirror {
    /// A double click selects by words, and a triple by lines.
    pub(in crate::mirror) fn click(&mut self, col: u16, row: u16, by: Behavior) {
        let mut gesture = Gesture::new().unwrap();
        let mut press = PressEvent::new().unwrap();
        // With no time, Ghostty takes every press as a first click, and selects by what a first click is set to.
        let behaviors = Behaviors::new().with_single_click_behavior(by);
        let (x, y) = (f64::from(col) + 0.5, f64::from(row) + 0.5);
        press.set_position(x * CELL, y * CELL).unwrap().set_behaviors(&behaviors).unwrap();
        let under = self.terminal.grid_ref(Point::Viewport(Coordinate { x: col, y: u32::from(row) })).unwrap();
        let selection = press.apply(&mut gesture, &self.terminal, under).unwrap();
        self.terminal.set_selection(selection).unwrap();
    }

    pub(in crate::mirror) fn select_all(&mut self) {
        let all = self.terminal.select_all().unwrap();
        self.terminal.set_selection(all).unwrap();
    }

    pub(in crate::mirror) fn clear_selection(&mut self) {
        self.terminal.set_selection(None).unwrap();
    }

    /// As Ghostty copies it. None while nothing is selected.
    pub(in crate::mirror) fn selected_text(&self) -> Option<String> {
        let selection = self.terminal.selection().unwrap()?;
        let mut formatter = Formatter::new(&self.terminal).unwrap();
        formatter.set_selection(Some(selection)).unwrap();
        self.history_read();
        formatter.set_format(Format::Plain).unwrap().set_unwrap(true).unwrap().set_trim(true).unwrap();
        Some(String::from_utf8_lossy(&formatter.format_alloc(None).unwrap()).into_owned())
    }
}
