//! The gallery's app has no paired hub for real, so these show it one.

#![cfg(test)]

use client_core::{OlderSide, RemoteHub};
use desktop::app::ConnectionFailure;
use protocol::pairing::Fingerprint;

use super::Driver;

impl Driver {
    pub(super) fn across_a_break(&mut self, older: OlderSide) {
        let view = self.view.clone();
        let failure = ConnectionFailure::RemoteProtocolBreak(older);
        self.cx.update(|cx| view.update(cx, |view, cx| view.show_failed(studio(), failure, cx)));
    }

    pub(super) fn on_a_paired_hub(&mut self) {
        let view = self.view.clone();
        self.cx.update(|cx| view.update(cx, |view, cx| view.as_if_paired_with(studio(), cx)));
    }
}

fn studio() -> RemoteHub {
    RemoteHub {
        hub_name: "Studio".to_string(),
        hosts: vec!["studio.local:7867".to_string()],
        fingerprint: Fingerprint::of_sha256([1; 32]),
        device_id: "dev-1".into(),
        token: "made-up".into(),
    }
}
