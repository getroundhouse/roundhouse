#![cfg(test)]

use std::time::Duration;

use super::Ui;

/// Longer than the app waits to show a tooltip or a hover card, and to hide one the pointer can move onto.
const LONGER_THAN_A_TOOLTIP_WAITS: Duration = Duration::from_secs(1);

impl Ui<'_> {
    pub(crate) fn wait_out_a_tooltip(&mut self) {
        self.cx.executor().advance_clock(LONGER_THAN_A_TOOLTIP_WAITS);
        self.frame();
    }
}
