use std::time::Instant;

use protocol::client::machines::{MacHubStart, MacPermission, MachinesClient};

use crate::support::{TIMEOUT, TestDaemon};

/// Which app macOS holds them for goes by how the hub was started, and a real check answers for each.
#[test]
fn a_macs_hub_says_how_it_was_started_and_what_macos_lets_its_agents_do() {
    let mut daemon = TestDaemon::start();
    for (args, started) in [
        (&["--on-demand", "--own-log"][..], Some(MacHubStart::Launcher)),
        (&["--on-demand"], Some(MacHubStart::App)),
        (&["--service"], Some(MacHubStart::Service)),
        (&[], None),
    ] {
        daemon.stop_hub();
        daemon.start_hub_with(args);
        let window = daemon.hub();
        let permissions = window.hub().client::<MachinesClient>().permissions();
        let until = Instant::now() + TIMEOUT;

        let said = rrpc::Pending::new(until, permissions.into_future()).wait().unwrap();

        let started = started.filter(|_| cfg!(target_os = "macos"));
        assert_eq!(said.map(|said| said.started), started, "{args:?}");
        if let Some(said) = said {
            let standings = [said.full_disk_access, said.screen_recording, said.control_other_apps];
            assert!(!standings.contains(&MacPermission::Unknown), "{standings:?}");
        }
    }
}
