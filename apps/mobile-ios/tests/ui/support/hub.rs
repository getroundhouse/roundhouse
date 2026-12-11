//! Helpers for opening a test [`Phone`] directly against an in-memory [`TestHub`] over an in-memory pipe.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use client_core::this_device::Preferences;
use client_core::{ClientError, Introduction};
use client_dial::PairedHub;
use gpui_kit::TestAppContext;
use mobile::MemoryVault;
use test_hub::TestHub;

use super::Phone;

impl<'a> Phone<'a> {
    pub(crate) fn open_on(cx: &'a mut TestAppContext, hub: &TestHub) -> Phone<'a> {
        let vault = Arc::new(MemoryVault::default());
        vault.keep(paired());
        let connector = hub.connector();
        let connect = move |_: &PairedHub| connector(&Introduction::from("roundhouse-ios"));
        Phone::opening(cx, vault, |vault, opened, options, cx| {
            mobile::open_window_connecting(vault, Preferences::in_memory(), opened, connect, options, cx)
        })
    }

    /// Opens the phone paired to two hubs, [`paired`] shown and [`den`] after it. The phone reaches the one shown only
    /// once `first_reachable` is set.
    pub(crate) fn open_on_paired_twice(
        cx: &'a mut TestAppContext,
        hub: &TestHub,
        preferences: Preferences,
        first_reachable: Arc<AtomicBool>,
    ) -> Phone<'a> {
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
        Phone::opening(cx, vault, |vault, opened, options, cx| {
            mobile::open_window_connecting(vault, preferences, opened, connect, options, cx)
        })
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
