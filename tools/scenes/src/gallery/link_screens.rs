use protocol::client::roundhouse_link::{NoCertificate, PublicAddressStanding};
use test_hub::{HubBuild, TestHub};

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::scenarios::conversation_on;

const ADDRESS: &str = "Public address";
const STATUS: &str = "public-address-status";
const HOSTNAME: &str = "kx7q3mzn1dyg5b8rcjw4tfeha6uo9s1ikx7q3mzn1dyg5b8rcjw4.hubs.example";

const fn page(name: &'static str, hub: fn() -> TestHub, shows: &'static [Step]) -> Screen {
    Screen { name, hub: Some(hub), frame: Frame::Layout, steps: shows }
}

const fn open(shows: &'static str) -> [Step; 5] {
    [
        Step::ClientSeven,
        Step::Select(FOCUS),
        Step::OpenSettings,
        Step::Click("settings-page-roundhouse-link"),
        Step::WaitFor(shows),
    ]
}

pub(super) const SCREENS: &[Screen] = &[
    page("settings-link", hub, &open(ADDRESS)),
    page("settings-link-turning-on", || on(PublicAddressStanding::TurningOn), &open(STATUS)),
    page("settings-link-on", || on(PublicAddressStanding::On { hostname: HOSTNAME.into() }), &open(STATUS)),
    page(
        "settings-link-no-certificate",
        || on(PublicAddressStanding::NoCertificate { why: NoCertificate::NoAnswer }),
        &open(STATUS),
    ),
    page(
        "settings-link-unreachable",
        || on(PublicAddressStanding::Unreachable { hostname: HOSTNAME.into() }),
        &open(STATUS),
    ),
    page("settings-link-blocked", || on(PublicAddressStanding::Blocked), &open(STATUS)),
    page("settings-link-other-relays", other_relays, &open(ADDRESS)),
];

fn hub() -> TestHub {
    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    conversation_on(&hub);
    hub
}

fn on(standing: PublicAddressStanding) -> TestHub {
    let hub = hub();
    hub.turn_on_public_address(standing);
    hub
}

fn other_relays() -> TestHub {
    let hub = TestHub::builder().build_info(HubBuild::as_service()).on_other_relays().build();
    conversation_on(&hub);
    hub
}
