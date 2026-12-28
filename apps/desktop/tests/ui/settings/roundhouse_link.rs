use gpui_kit::{ClipboardItem, TestAppContext};
use protocol::client::roundhouse_link::{NoCertificate, PublicAddressStanding, TurningOnStep};
use test_hub::TestHub;

use super::open_settings;
use crate::catching_up::connect_again;
use crate::support::Ui;

const PAGE: &str = "settings-page-roundhouse-link";
const RELAYS: &str = "Relays";
const ADDRESS: &str = "Public address";
const STATUS: &str = "public-address-status";
const AGAIN: &str = "public-address-again";
const TRY: &str = "RoundhouseLink.try_public_address";
const HOSTNAME: &str = "ada.hubs.example";

fn on() -> PublicAddressStanding {
    PublicAddressStanding::On { hostname: HOSTNAME.into() }
}

fn unreachable() -> PublicAddressStanding {
    PublicAddressStanding::Unreachable { hostname: HOSTNAME.into() }
}

fn open<'a>(cx: &'a mut TestAppContext, hub: &TestHub) -> Ui<'a> {
    let mut ui = Ui::open_on(cx, hub);
    open_settings(&mut ui);
    ui.wait("the hub to say how its address is doing", |ui| ui.has(PAGE));
    ui.click(PAGE);
    ui
}

/// Whether it's on, and whether it can be flipped.
fn switch(ui: &mut Ui<'_>, name: &str) -> (bool, bool) {
    let switch = &ui.labelled(name)[0];
    (switch.checked() == Some(true), switch.disabled() != Some(true))
}

fn says(ui: &mut Ui<'_>, words: &str) {
    ui.wait(words, |ui| ui.label(STATUS).is_some_and(|said| said.contains(words)));
}

#[gpui_kit::test]
fn the_switch_shows_what_was_chosen_and_under_it_whether_the_address_works(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut ui = open(cx, &hub);
    ui.wait("the hub's switches", |ui| switch(ui, ADDRESS) == (false, true));
    assert_eq!(switch(&mut ui, RELAYS), (true, false));
    assert!(!ui.has(STATUS));

    ui.click_label(ADDRESS);
    ui.wait("the address to be on", |ui| switch(ui, ADDRESS) == (true, true));
    hub.hub().say_of_public_address(PublicAddressStanding::TurningOn, true);
    says(&mut ui, "Turning on.");
    for (step, words) in [
        (TurningOnStep::Certificate, "Getting a certificate."),
        (TurningOnStep::Dns, "Waiting for DNS."),
        (TurningOnStep::Check, "Checking that it works."),
    ] {
        hub.hub().say_public_address_waits_for(step);
        says(&mut ui, words);
    }
    for (standing, words, tries_again) in [
        (PublicAddressStanding::NoCertificate { why: NoCertificate::NoAnswer }, "service is unavailable", true),
        (PublicAddressStanding::NoCertificate { why: NoCertificate::Clock }, "clock", true),
        (PublicAddressStanding::NoCertificate { why: NoCertificate::TooManyNewHubs }, "Too many new hubs", true),
        (PublicAddressStanding::NoCertificate { why: NoCertificate::NoMoreCertificates }, "Let’s Encrypt", true),
        (PublicAddressStanding::NoCertificate { why: NoCertificate::Unknown }, "log", true),
        (unreachable(), "isn’t answering", true),
        (PublicAddressStanding::Blocked, "Roundhouse has blocked", false),
        (on(), HOSTNAME, false),
    ] {
        hub.hub().say_of_public_address(standing, false);
        says(&mut ui, words);
        assert_eq!(ui.has(AGAIN), tries_again, "{words}");
        assert_eq!(switch(&mut ui, ADDRESS), (true, true), "{words}");
    }
    ui.cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
    ui.click("copy-public-address");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(HOSTNAME));

    ui.click_label(ADDRESS);
    ui.wait("the address to be off", |ui| switch(ui, ADDRESS) == (false, true));
    assert!(!ui.has(STATUS), "the hub hasn't closed it yet, and the switch already says it's off");
}

#[gpui_kit::test]
fn checking_again_asks_the_hub_once_and_waits_until_its_done(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    hub.turn_on_public_address(unreachable());
    let mut ui = open(cx, &hub);
    ui.wait("the button", |ui| ui.on(AGAIN));

    ui.click(AGAIN);
    ui.wait("the hub to be asked", |_| hub.asked().count(TRY) == 1);
    let failed = |why| PublicAddressStanding::NoCertificate { why };
    // The test hub publishes the message first. Set trying before the clock message so it comes with the spinner.
    hub.hub().say_of_public_address(unreachable(), true);
    hub.hub().say_of_public_address(failed(NoCertificate::Clock), true);
    says(&mut ui, "clock");
    let with_spinner = ui.bounds(AGAIN).size.width;
    ui.click(AGAIN);
    ui.cx.run_until_parked();
    assert_eq!(hub.asked().count(TRY), 1, "the hub is still at it");

    hub.hub().say_of_public_address(failed(NoCertificate::NoAnswer), false);
    says(&mut ui, "service is unavailable");
    // Try now still reports as enabled while its spinner takes up room and blocks clicks.
    ui.wait("Try now to lose its spinner", |ui| ui.bounds(AGAIN).size.width < with_spinner);
    hub.wire().disconnect_after_next_seven(TRY);
    ui.click(AGAIN);
    ui.wait("why it couldn't ask", |ui| ui.has("refused-public-address-again"));

    hub.hub().say_of_public_address(on(), false);
    ui.wait("the address to work", |ui| !ui.has(AGAIN));
    assert!(!ui.has("refused-public-address-again"), "it's still said that the hub couldn't be asked");
}

#[gpui_kit::test]
fn the_switches_stay_as_they_were_but_cant_be_flipped_while_the_hub_is_away(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    hub.turn_on_public_address(on());
    let mut ui = open(cx, &hub);
    ui.wait("the hub's switches", |ui| switch(ui, ADDRESS) == (true, true));

    hub.go_away();

    ui.wait("the switch to wait", |ui| switch(ui, ADDRESS) == (true, false));
    assert_eq!(switch(&mut ui, RELAYS), (true, false));

    hub.come_back();
    connect_again(&mut ui);

    ui.wait("the hub's switches again", |ui| switch(ui, ADDRESS) == (true, true));
}

#[gpui_kit::test]
fn a_hub_on_other_relays_says_why_it_cant_have_an_address(cx: &mut TestAppContext) {
    let hub = TestHub::builder().on_other_relays().build();
    let mut ui = open(cx, &hub);

    ui.wait("the hub's switches", |ui| ui.has("public-address-note"));

    assert_eq!(switch(&mut ui, RELAYS), (false, false));
    assert_eq!(switch(&mut ui, ADDRESS), (false, false));
    assert!(ui.label("relays-note").unwrap().contains("ROUNDHOUSE_RELAYS"));
}

#[gpui_kit::test]
fn a_hub_from_before_the_page_doesnt_have_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (_dir, source) = crate::support::direct_source(&hub);
    let connect = hub.connector_allowing(|request| {
        let known = request.method.name != "RoundhouseLink.public_address";
        async move { known }
    });
    let mut ui = Ui::open_on_source(cx, source.with_direct(connect));
    open_settings(&mut ui);

    ui.click("settings-page-hub-general");
    ui.wait("the hub's switches", |ui| switch(ui, super::KEEP_AWAKE).1);
    ui.cx.run_until_parked();

    assert!(!ui.has(PAGE));
}
