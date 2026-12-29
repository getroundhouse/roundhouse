use client_core::ListWatch;
use protocol::client::hub::HubClient;
use protocol::client::system_permissions::{MacOsHubStart, MacOsPermission, SystemPermissions};

use crate::support::{TestDaemon, wait_until};

/// Which app macOS holds them for goes by how the hub was started, and a real check answers for each.
#[test]
fn a_macs_hub_says_how_it_was_started_and_what_macos_lets_its_agents_do() {
    let mut daemon = TestDaemon::start();
    for (args, started) in [
        (&["--on-demand", "--own-log"][..], Some(MacOsHubStart::Launcher)),
        (&["--on-demand"], Some(MacOsHubStart::App)),
        (&["--service"], Some(MacOsHubStart::Service)),
        (&[], None),
    ] {
        daemon.stop_hub();
        daemon.start_hub_with(args);
        let window = daemon.hub();
        let followed = ListWatch::new(window.hub().client::<HubClient>().system_permissions());

        window.hub().send(|api: HubClient| api.refresh_system_permissions()).wait().unwrap();

        let said = || {
            followed.current().unwrap().and_then(|last| last.value.permissions).map(|said| match said {
                SystemPermissions::MacOs(said) => said,
                SystemPermissions::Unknown => panic!("a system this client doesn't know"),
            })
        };
        wait_until("what the check found", || {
            started.is_none()
                || cfg!(not(target_os = "macos"))
                || said().is_some_and(|said| said.full_disk_access != MacOsPermission::Unknown)
        });
        let said = said();
        let started = started.filter(|_| cfg!(target_os = "macos"));
        assert_eq!(said.map(|said| said.started), started, "{args:?}");
        if let Some(said) = said {
            let standings = [said.full_disk_access, said.screen_recording, said.control_other_apps];
            assert!(!standings.contains(&MacOsPermission::Unknown), "{standings:?}");
        }
    }
}
