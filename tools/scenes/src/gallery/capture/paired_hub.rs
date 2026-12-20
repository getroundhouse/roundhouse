//! The gallery's app has no paired hub for real, so these show it one.

use client_core::OlderSide;
use client_dial::PairedHub;
use desktop::app::ConnectionFailure;

use super::Driver;

impl Driver {
    pub(super) fn across_a_break(&mut self, older: OlderSide) {
        let view = self.view.clone();
        let failure = ConnectionFailure::RemoteProtocolBreak(older);
        self.cx.update(|cx| view.update(cx, |view, cx| view.show_failed(Some(paired("Studio")), failure, cx)));
    }

    pub(super) fn unreachable(&mut self) {
        self.cx.update(|cx| {
            self.view
                .update(cx, |view, cx| view.show_failed(Some(paired("Studio")), ConnectionFailure::Unreachable, cx));
        });
    }

    pub(super) fn on_a_paired_hub(&mut self, name: &str) {
        let view = self.view.clone();
        self.cx.update(|cx| view.update(cx, |view, cx| view.as_if_paired_with(paired(name), cx)));
    }
}

fn paired(name: &str) -> PairedHub {
    PairedHub {
        hub_name: name.to_string(),
        hub_key: "ab".repeat(32).into(),
        relay: Some("https://usw1.relay.getroundhouse.dev/".to_string()),
        direct: Vec::new(),
    }
}
