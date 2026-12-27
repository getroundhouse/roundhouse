use std::path::Path;

use client_dial::PairedHub;
use desktop::app::HubSource;
use local_hub::Daemon;
use local_hub::service::launchd::launch_daemon;
use local_hub::service::{Definition, Manager, Service};
use protocol::paths::Paths;

/// A test's app looks for it in the test's own directory, where an app looks where launchd keeps it.
pub const SERVICE: &str = "dev.getroundhouse.hub.plist";

/// Writes a service definition at `at`, as `roundhouse hub install` writes one.
#[expect(clippy::unwrap_used, reason = "a broken fixture must fail the test")]
pub fn install_a_service(paths: &Paths, at: &Path) -> Definition {
    let data_dir = &paths.data_dir;
    let service = Service {
        user: "ada".to_owned(),
        program: data_dir.join("service/current/roundhoused"),
        launcher: None,
        working_dir: data_dir.clone(),
        log: paths.log.clone(),
        environment: vec![(protocol::paths::ENV_HOME, data_dir.to_string_lossy().into_owned())],
    };
    std::fs::write(at, launch_daemon(&service)).unwrap();
    Definition { manager: Manager::Launchd, path: at.to_path_buf() }
}

/// A daemon that doesn't exist, so the app can't start a real hub in its place. Its path is the same every run, since
/// the app shows it when it can't start one.
#[expect(clippy::unwrap_used, reason = "a broken fixture must fail the test")]
pub fn hub_source(runtime: &tokio::runtime::Handle, dir: &Path, version: &'static str, number: u64) -> HubSource {
    // Even a window on a direct connection can switch to a paired hub.
    local_hub::use_test_keys();
    let paths = protocol::paths::resolve(|name| match name {
        protocol::paths::ENV_HOME => Some(dir.join("home").to_string_lossy().into_owned()),
        protocol::paths::ENV_WORKSPACES => Some(dir.join("workspaces").to_string_lossy().into_owned()),
        _ => None,
    })
    .unwrap();
    // A service in its own directory, which a test writes there, rather than where launchd keeps one.
    let service = Definition { manager: Manager::Launchd, path: dir.join(SERVICE) };
    let daemon = Daemon::in_place("/nonexistent/roundhoused").with_service_defined_at(service);
    let mut source = HubSource::local(runtime.clone(), paths, daemon, protocol::Build::UNSTAMPED);
    source.build_number = Some(number);
    source.build_version = version;
    source
}

/// No hub answers to it.
pub fn paired_hub(name: &str) -> PairedHub {
    PairedHub {
        hub_name: name.to_string(),
        hub_key: "ab".repeat(32).into(),
        relay: Some("https://usw1.relay.getroundhouse.dev/".to_string()),
        direct: Vec::new(),
    }
}
