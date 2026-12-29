//! Helpers for opening a test [`Phone`] directly against an in-memory [`TestHub`] over an in-memory pipe.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use client_core::Introduction;
use client_core::this_device::Preferences;
use client_dial::PairedHub;
use gpui_kit::TestAppContext;
use mobile::MemoryVault;
use protocol::model::Workspace;
use test_hub::TestHub;

use super::Phone;

impl<'a> Phone<'a> {
    pub(crate) fn open_on(cx: &'a mut TestAppContext, hub: &TestHub) -> Phone<'a> {
        Phone::open_on_kept(cx, hub, &[paired()], Preferences::in_memory(), |_| true)
    }

    /// Opens the phone paired to one hub, which it connects to through `connect`.
    pub(crate) fn open_connecting(
        cx: &'a mut TestAppContext,
        connect: impl Fn(&Introduction) -> client_core::Result<client_core::Connection> + Send + Sync + 'static,
    ) -> Phone<'a> {
        let vault = Arc::new(MemoryVault::default());
        vault.keep(paired());
        let connect = move |_: &PairedHub, introduction: Introduction| connect(&introduction);
        Phone::opening(cx, vault, Preferences::in_memory(), |startup, options, cx| {
            mobile::open_window_connecting(startup, connect, options, cx)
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
        let reaches =
            move |kept: &PairedHub| kept.hub_key != paired().hub_key || first_reachable.load(Ordering::Relaxed);
        Phone::open_on_kept(cx, hub, &[den(), paired()], preferences, reaches)
    }

    /// Opens the phone paired with each of `kept`, the last shown. Each is `hub` while `reaches` says so, and times out
    /// otherwise, as a hub whose computer is asleep does.
    pub(crate) fn open_on_kept(
        cx: &'a mut TestAppContext,
        hub: &TestHub,
        kept: &[PairedHub],
        preferences: Preferences,
        reaches: impl Fn(&PairedHub) -> bool + Send + Sync + 'static,
    ) -> Phone<'a> {
        let vault = Arc::new(MemoryVault::default());
        for paired in kept {
            vault.keep(paired.clone());
        }
        let connector = hub.connector_with_seven();
        let connect = move |paired: &PairedHub, introduction: Introduction| {
            if !reaches(paired) {
                return Err(rrpc::Error::Timeout.into());
            }
            connector(&introduction)
        };
        Phone::opening(cx, vault, preferences, |startup, options, cx| {
            mobile::open_window_connecting(startup, connect, options, cx)
        })
    }

    /// Waits for all in-flight hub commands started on the phone's active hub to complete.
    pub(crate) fn wait_for_commands(&mut self) {
        self.frame();
        let Some(finished) = self.cx.update(|cx| self.app.read(cx).commands_finished(cx)) else { return };
        self.wait("the pending commands to finish", |_| finished.try_recv().is_ok());
        self.frame();
    }
}

/// A repository with one ready workspace in it.
pub(crate) fn a_workspace(hub: &TestHub) -> Workspace {
    let project = hub.project("signals");
    let id = hub.workspace(&project, "ledger");
    hub.workspace_record(&id)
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
