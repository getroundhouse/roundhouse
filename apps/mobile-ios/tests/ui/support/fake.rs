//! A fake hub serving a fixed world over the real protocol, for a test with no hub, worker or agent to wait for.

use std::sync::Arc;

use client_core::fake_hub::{self, Serving, World};
use client_core::stand_in_hub;
use client_dial::PairedHub;
use gpui_kit::TestAppContext;
use mobile::{MemoryVault, Vault as _};
use tempfile::TempDir;

use super::Phone;

pub(crate) struct FakeHub {
    _serving: Serving,
    _dir: TempDir,
}

impl<'a> Phone<'a> {
    /// The hub goes with the test, so it's returned to be kept.
    pub(crate) fn on_a_fake_hub(cx: &'a mut TestAppContext, world: World) -> (FakeHub, Phone<'a>) {
        // Under /tmp because of the socket path limit.
        let dir = tempfile::Builder::new().prefix("phone-fake-").tempdir_in("/tmp").unwrap();
        let socket = dir.path().join("hub.sock");
        let serving = fake_hub::serve(&socket, world);
        let vault = Arc::new(MemoryVault::default());
        vault.save(&paired()).unwrap();
        let connect = move |_: &PairedHub| stand_in_hub::connect_at(&socket, "roundhouse-ios");
        let phone = Phone::opening(cx, vault, |vault, opened, options, cx| {
            mobile::open_window_connecting(vault, opened, connect, options, cx)
        });
        (FakeHub { _serving: serving, _dir: dir }, phone)
    }
}

fn paired() -> PairedHub {
    PairedHub {
        hub_name: "Studio".to_string(),
        hub_key: "ab".repeat(32).into(),
        relay: None,
        direct: vec!["127.0.0.1:1".parse().unwrap()],
    }
}
