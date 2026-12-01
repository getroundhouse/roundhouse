//! A paired hub, which the gallery's app has none of for real: one that can't be used, and the hub it's on, taken as one.

#![cfg(test)]

use client_core::OlderSide;
use client_dial::PairedHub;
use desktop::app::{ConnectionFailure, Remote};

use super::Driver;

impl Driver {
    /// Shows a paired hub as across a protocol break, with `older` the older side.
    pub(super) fn across_a_break(&mut self, older: OlderSide) {
        let view = self.view.clone();
        let failure = ConnectionFailure::RemoteProtocolBreak(older);
        self.cx.update(|cx| view.update(cx, |view, cx| view.show_failed(studio(), failure, cx)));
    }

    /// Has the app take the hub it's connected to as the paired hub Studio, on another machine.
    pub(super) fn on_a_paired_hub(&mut self) {
        let view = self.view.clone();
        self.cx.update(|cx| view.update(cx, |view, cx| view.as_if_paired_with(studio(), cx)));
    }
}

/// The paired hub the gallery's app is shown on, which it has none of for real.
fn studio() -> Remote {
    Remote::ByKey(PairedHub {
        hub_name: "Studio".to_string(),
        hub_key: "ab".repeat(32),
        relay: Some("https://usw1.relay.getroundhouse.dev/".to_string()),
        direct: Vec::new(),
        device_id: "dev-1".into(),
    })
}
