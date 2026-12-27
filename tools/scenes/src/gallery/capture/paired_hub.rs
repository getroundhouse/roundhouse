//! The gallery's app has no paired hub for real, so these show it one.

use client_core::OlderSide;
use desktop::app::ConnectionFailure;

use super::Driver;
use crate::support::paired_hub;

impl Driver {
    pub(super) fn across_a_break(&mut self, older: OlderSide) {
        let view = self.view.clone();
        let failure = ConnectionFailure::RemoteProtocolBreak(older);
        self.cx.update(|cx| view.update(cx, |view, cx| view.show_failed(Some(paired_hub("Studio")), failure, cx)));
    }

    pub(super) fn unreachable(&mut self) {
        self.cx.update(|cx| {
            self.view.update(cx, |view, cx| {
                view.show_failed(Some(paired_hub("Studio")), ConnectionFailure::Unreachable, cx);
            });
        });
    }

    pub(super) fn on_a_paired_hub(&mut self, name: &str) {
        let view = self.view.clone();
        self.cx.update(|cx| view.update(cx, |view, cx| view.as_if_paired_with(paired_hub(name), cx)));
    }
}
