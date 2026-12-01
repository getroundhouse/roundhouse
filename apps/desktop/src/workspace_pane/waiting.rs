//! Tells the pane what the app is waiting on the hub for, so the pane's own buttons for it wait too.

use gpui_kit::Context;

use super::WorkspacePane;
use crate::busy::Busy;

impl WorkspacePane {
    pub(crate) fn set_busy(&mut self, busy: Busy, cx: &mut Context<Self>) {
        self.busy = busy;
        cx.notify();
    }

    pub(crate) fn set_retitling(&mut self, retitling: bool, cx: &mut Context<Self>) {
        self.retitling = retitling;
        cx.notify();
    }
}
