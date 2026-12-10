//! An in-memory real hub serving a seeded world over an in-memory pipe, for tests with no daemon process or socket.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use client_core::this_device::Preferences;
use client_core::{ClientError, Introduction};
use client_dial::PairedHub;
use gpui_kit::TestAppContext;
use mobile::MemoryVault;
use test_hub::{TestHub, World};

use super::Phone;

pub(crate) struct FakeHub {
    hub: TestHub,
}

impl FakeHub {
    pub(crate) fn wire(&self) -> &test_hub::WireRules {
        self.hub.wire()
    }
}

impl<'a> Phone<'a> {
    /// The hub goes with the test, so it's returned to be kept.
    pub(crate) fn on_a_fake_hub(cx: &'a mut TestAppContext, world: World) -> (FakeHub, Phone<'a>) {
        let hub = TestHub::start(world);
        let vault = Arc::new(MemoryVault::default());
        vault.keep(paired());
        let connector = hub.connector();
        let connect = move |_: &PairedHub| connector(&Introduction::from("roundhouse-ios"));
        let phone = Phone::opening(cx, vault, |vault, opened, options, cx| {
            mobile::open_window_connecting(vault, Preferences::in_memory(), opened, connect, options, cx)
        });
        (FakeHub { hub }, phone)
    }

    /// The test hub, paired as two hubs, [`paired`] shown and [`den`] after it. The phone reaches the one shown only
    /// once `first_reachable` is set.
    pub(crate) fn on_a_fake_hub_paired_twice(
        cx: &'a mut TestAppContext,
        world: World,
        preferences: Preferences,
        first_reachable: Arc<AtomicBool>,
    ) -> (FakeHub, Phone<'a>) {
        let hub = TestHub::start(world);
        let vault = Arc::new(MemoryVault::default());
        vault.keep(den());
        vault.keep(paired());
        let connector = hub.connector();
        let connect = move |hub: &PairedHub| {
            if hub.hub_key == paired().hub_key && !first_reachable.load(Ordering::Relaxed) {
                return Err(ClientError::Io(std::io::Error::from(std::io::ErrorKind::TimedOut)));
            }
            connector(&Introduction::from("roundhouse-ios"))
        };
        let phone = Phone::opening(cx, vault, |vault, opened, options, cx| {
            mobile::open_window_connecting(vault, preferences, opened, connect, options, cx)
        });
        (FakeHub { hub }, phone)
    }
}

pub(crate) fn paired() -> PairedHub {
    PairedHub {
        hub_name: "Studio".to_string(),
        hub_key: "ab".repeat(32).into(),
        relay: None,
        direct: vec!["127.0.0.1:1".parse().unwrap()],
    }
}

pub(crate) fn den() -> PairedHub {
    PairedHub { hub_name: "Den".to_string(), hub_key: "cd".repeat(32).into(), ..paired() }
}
