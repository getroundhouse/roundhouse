use client_telemetry::Delivery;
use gpui_kit::{App, AppContext as _, Global, Task};
use protocol::model::HubKey;

use crate::PairedHubs;

struct Diagnostics {
    delivery: Delivery,
    shown: Option<HubKey>,
}

impl Global for Diagnostics {}

#[cfg(target_os = "ios")]
pub fn start(dir: &std::path::Path, directives: Option<&str>, hubs: Option<&PairedHubs>) -> impl Global + use<> {
    let mut diagnostics = Diagnostics::new();
    let setup = telemetry_sdk::Telemetry::client(diagnostics.delivery.exporter(), directives);
    let path = dir.join("app.log");
    telemetry_sdk::move_aside_if_long(&path);
    let setup = if let Ok(file) = std::fs::create_dir_all(dir).and_then(|()| open(&path)) {
        setup.json_to(std::sync::Arc::new(file))
    } else {
        eprintln!("couldn't open the app's private log, writing to stderr");
        setup.text_to(std::io::stderr)
    };
    if setup.start().is_err() {
        eprintln!("couldn't start the app's telemetry");
    }
    // Delivery reports startup failures to the private log.
    diagnostics.start_delivery(dir, hubs);
    tracing::info!(name: "app.started", "The app started");
    diagnostics
}

impl Diagnostics {
    #[cfg(any(target_os = "ios", test))]
    fn new() -> Self {
        Self { delivery: Delivery::new(telemetry_sdk::client::Service::IOS, Vec::new()), shown: None }
    }

    #[cfg(any(target_os = "ios", test))]
    fn start_delivery(&mut self, dir: &std::path::Path, hubs: Option<&PairedHubs>) {
        // Opening the queue with an empty list would discard every pending delivery.
        let Some(hubs) = hubs else {
            tracing::warn!(name: "app.telemetry_unavailable", "Couldn't read paired hubs for telemetry");
            return;
        };
        self.set_paired(hubs);
        if let Ok(directory) = queue_directory(dir) {
            self.delivery.start(directory);
        } else {
            tracing::warn!(name: "app.telemetry_unavailable", "Couldn't prepare private storage for telemetry");
        }
    }

    fn set_paired(&mut self, hubs: &PairedHubs) {
        self.shown = hubs.shown().map(|hub| hub.hub_key.clone());
        self.delivery.set_paired(hubs.all().iter().map(|hub| hub.hub_key.clone()).collect());
    }
}

#[cfg(any(target_os = "ios", test))]
pub(crate) fn queue_directory(dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let directory = dir.join("telemetry");
    crate::private::create_dir(&directory)?;
    Ok(directory)
}

#[cfg(any(target_os = "ios", all(test, target_os = "macos")))]
pub(crate) fn open(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let file = crate::private::file_options().create(true).append(true).open(path)?;
    crate::private::exclude_from_backups(path)?;
    Ok(file)
}

pub(crate) fn paired(hubs: &PairedHubs, cx: &mut App) {
    if cx.has_global::<Diagnostics>() {
        cx.global_mut::<Diagnostics>().set_paired(hubs);
    }
}

pub(crate) fn show(key: &HubKey, cx: &mut App) {
    if cx.has_global::<Diagnostics>() {
        cx.global_mut::<Diagnostics>().shown = Some(key.clone());
    }
}

pub(crate) fn attach(key: &HubKey, hub: &client_core::Hub, cx: &App) {
    if let Some(diagnostics) = cx.try_global::<Diagnostics>() {
        diagnostics.delivery.attach(key.clone(), hub.clone());
    }
}

pub(crate) fn connected(key: &HubKey, connected: bool, cx: &App) {
    let Some(diagnostics) = cx.try_global::<Diagnostics>() else { return };
    let _owner = diagnostics.delivery.for_hub(key);
    if connected {
        tracing::info!(name: "app.connected", "The hub connection is ready");
    } else {
        tracing::info!(name: "app.disconnected", "The hub connection was lost");
    }
}

pub(crate) fn recording(cx: &App) -> Option<impl Drop + use<>> {
    let diagnostics = cx.try_global::<Diagnostics>()?;
    let hub = diagnostics.shown.as_ref()?;
    Some(diagnostics.delivery.for_hub(hub))
}

pub(crate) fn flush(cx: &App) -> Task<()> {
    let pending = cx.try_global::<Diagnostics>().map(|d| d.delivery.clone());
    cx.background_spawn(async move {
        if let Some(delivery) = pending {
            delivery.flush();
        }
    })
}

#[cfg(test)]
mod tests {
    use client_dial::PairedHub;
    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn recording_follows_the_shown_hub_until_the_last_pairing_is_forgotten(cx: &mut TestAppContext) {
        let mut hubs = PairedHubs::default();
        let first = HubKey::from("first");
        let second = HubKey::from("second");
        let hub = |key| PairedHub { hub_key: key, hub_name: String::new(), relay: None, direct: Vec::new() };
        hubs.keep(hub(first.clone()));
        cx.update(|cx| {
            cx.set_global(Diagnostics::new());
            paired(&hubs, cx);
            assert!(recording(cx).is_some());
            hubs.keep(hub(second.clone()));
            paired(&hubs, cx);
            assert_eq!(cx.global::<Diagnostics>().shown.as_ref(), Some(&second));

            show(&first, cx);
            assert_eq!(cx.global::<Diagnostics>().shown.as_ref(), Some(&first));
            hubs.forget(&first);
            paired(&hubs, cx);
            assert_eq!(cx.global::<Diagnostics>().shown.as_ref(), Some(&second));

            hubs.forget(&second);
            paired(&hubs, cx);
            assert!(recording(cx).is_none());
        });
    }

    #[test]
    fn a_blocked_queue_directory_reports_the_failure_without_starting_delivery() {
        let log = telemetry_sdk::testing::Logs::capture();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("telemetry"), b"occupied").unwrap();
        let hubs = PairedHubs::default();
        let mut diagnostics = Diagnostics::new();

        diagnostics.start_delivery(dir.path(), Some(&hubs));

        assert!(!diagnostics.delivery.has_writer());
        assert!(log.events().iter().any(|event| event["event"] == "app.telemetry_unavailable"));
    }

    #[test]
    fn unreadable_pairings_leave_the_queue_closed_until_a_launch_can_read_them() {
        use crate::{DeviceVault, Vault as _, VaultError};

        let dir = tempfile::tempdir().unwrap();
        let vault = DeviceVault::new(dir.path());
        let file = dir.path().join("hubs.json");
        assert_eq!(vault.load().unwrap(), PairedHubs::default());
        std::fs::create_dir(&file).unwrap();
        assert!(matches!(vault.load(), Err(VaultError::File { .. })));
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, b"{").unwrap();
        let log = telemetry_sdk::testing::Logs::capture();
        let mut diagnostics = Diagnostics::new();

        diagnostics.start_delivery(dir.path(), vault.load().ok().as_ref());

        assert!(!diagnostics.delivery.has_writer());
        assert!(!dir.path().join("telemetry").exists());
        assert!(log.events().iter().any(|event| event["event"] == "app.telemetry_unavailable"));

        vault.save(&PairedHubs::default()).unwrap();
        let mut next = Diagnostics::new();
        next.start_delivery(dir.path(), vault.load().ok().as_ref());
        assert!(next.delivery.has_writer());
        next.delivery.flush();
    }
}
