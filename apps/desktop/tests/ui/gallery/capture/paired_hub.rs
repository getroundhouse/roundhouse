//! The gallery's app has no paired hub for real, so these show it one.

#![cfg(test)]

use client_core::OlderSide;
use client_dial::PairedHub;
use desktop::app::ConnectionFailure;

use super::Driver;

impl Driver {
    pub(super) fn across_a_break(&mut self, older: OlderSide) {
        let view = self.view.clone();
        let failure = ConnectionFailure::RemoteProtocolBreak(older);
        self.cx.update(|cx| view.update(cx, |view, cx| view.show_failed(Some(studio()), failure, cx)));
    }

    pub(super) fn on_a_paired_hub(&mut self) {
        let view = self.view.clone();
        self.cx.update(|cx| view.update(cx, |view, cx| view.as_if_paired_with(studio(), cx)));
    }
}

fn studio() -> PairedHub {
    PairedHub {
        hub_name: "Studio".to_string(),
        hub_key: "ab".repeat(32).into(),
        relay: Some("https://usw1.relay.getroundhouse.dev/".to_string()),
        direct: Vec::new(),
    }
}
