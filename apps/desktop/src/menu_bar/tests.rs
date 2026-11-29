use super::entries::{Hub, Managed, Paired, ServiceUpdate, ThisMac, entries};
use super::keeping::kept;
use super::{Choice, Entry};
use crate::app::StoppedHub;
use crate::names::THIS_MACHINE;
use local_hub::service::Manager;

fn says(text: &str) -> Entry {
    Entry::Says(text.to_string())
}

fn does(choice: Choice, name: &str) -> Entry {
    Entry::Does(choice, name.to_string())
}

fn state(state: &str) -> Entry {
    says(&format!("{THIS_MACHINE}'s hub: {state}"))
}

/// What ends every menu.
fn open_and_quit() -> [Entry; 4] {
    [Entry::Line, does(Choice::Open, "Open Roundhouse"), Entry::Line, does(Choice::Quit, "Quit Roundhouse")]
}

fn running(managed: Managed) -> ThisMac {
    ThisMac::Running { hub: Hub { version: "0.1.400".to_string(), agents: 2, other_clients: 1 }, managed }
}

/// What a running hub says of itself, whoever manages it.
fn status() -> [Entry; 4] {
    [state("Running"), says("Version 0.1.400"), says("2 agents at work"), says("1 other client connected")]
}

/// The menu lists this Mac's hub, then what can be done with it, which depends on who manages it: the app stops and
/// restarts its own, and starts it once it's stopped, a service updates itself when it has found a release, and a hub
/// started by hand is its owner's. Open Roundhouse and Quit Roundhouse end it.
#[test]
fn what_the_item_offers_depends_on_who_manages_the_hub() {
    let offered = ServiceUpdate::Offered("0.1.410".to_string());
    let updating = ServiceUpdate::Updating("0.1.410".to_string());
    let service = || says("Installed as a service");
    let cases = [
        (
            "the app's",
            running(Managed::App),
            vec![does(Choice::Stop, "Stop Hub"), does(Choice::Restart, "Restart Hub")],
        ),
        ("a service with nothing newer", running(Managed::Service(None)), vec![service()]),
        (
            "a service that found a release",
            running(Managed::Service(Some(offered))),
            vec![service(), does(Choice::Update, "Update Hub to 0.1.410")],
        ),
        (
            "a service updating",
            running(Managed::Service(Some(updating))),
            vec![service(), says("Updating to 0.1.410…")],
        ),
        ("started by hand", running(Managed::ByHand), vec![says("Started by hand")]),
    ];
    for (name, this_mac, offers) in cases {
        let want: Vec<Entry> = status().into_iter().chain(offers).chain(open_and_quit()).collect();

        assert_eq!(entries(&this_mac, None), want, "{name}");
    }
}

/// A hub that isn't running has only how it stands, and Start where the app can start it: one it stopped, one that
/// failed to start, and a service's that its manager starts for whoever asks, which launchd does and systemd doesn't.
#[test]
fn a_hub_that_isnt_running_says_so_and_the_app_s_own_can_be_started() {
    let cases = [
        (ThisMac::Stopped(StoppedHub::Own), vec![state("Stopped"), does(Choice::Start, "Start Hub")]),
        (
            ThisMac::Stopped(StoppedHub::Service(Manager::Launchd)),
            vec![state("Stopped"), says("Installed as a service"), does(Choice::Start, "Start Hub")],
        ),
        (
            ThisMac::Stopped(StoppedHub::Service(Manager::Systemd)),
            vec![state("Stopped"), says("Installed as a service")],
        ),
        (ThisMac::NotRunning, vec![state("Not running"), does(Choice::Start, "Start Hub")]),
        (ThisMac::Connecting, vec![state("Connecting…")]),
        (ThisMac::Unread, vec![state("Running")]),
    ];
    for (this_mac, first) in cases {
        let want: Vec<Entry> = first.into_iter().chain(open_and_quit()).collect();

        assert_eq!(entries(&this_mac, None), want, "{this_mac:?}");
    }
}

/// While the window shows a paired hub, the menu says how it stands under this Mac's, with its version only while the
/// app is connected to it.
#[test]
fn a_paired_hub_the_window_shows_is_under_this_mac_s() {
    let connected =
        Paired { name: "studio".to_string(), state: "Connected", version: Some("0.1.390".into()), agents: 1 };
    let offline = Paired { state: "Offline", version: None, agents: 0, ..connected.clone() };

    let shown = entries(&running(Managed::ByHand), Some(&connected));
    let unreached = entries(&ThisMac::Stopped(StoppedHub::Own), Some(&offline));

    let paired = [Entry::Line, says("studio: Connected"), says("Version 0.1.390"), says("1 agent at work")];
    let want: Vec<Entry> =
        status().into_iter().chain([says("Started by hand")]).chain(paired).chain(open_and_quit()).collect();
    assert_eq!(shown, want);
    let paired = [Entry::Line, says("studio: Offline"), says("No agents at work")];
    let want: Vec<Entry> =
        [state("Stopped"), does(Choice::Start, "Start Hub")].into_iter().chain(paired).chain(open_and_quit()).collect();
    assert_eq!(unreached, want);
}

/// Each choice comes back from the entry that carries it, and nothing else is one.
#[test]
fn a_choice_is_found_again_from_the_entry_that_carries_it() {
    for choice in [Choice::Open, Choice::Start, Choice::Stop, Choice::Restart, Choice::Update, Choice::Quit] {
        assert_eq!(Choice::from_tag(choice.tag()), Some(choice));
    }
    assert_eq!(Choice::from_tag(0), None);
    assert_eq!(Choice::from_tag(-1), None);
    assert_eq!(Choice::from_tag(7), None);
}

/// A release keeps running in the menu bar until someone turns it off, and a build from a checkout doesn't until they
/// turn it on, as the owner decided. Either keeps what was chosen, and with no place in the menu bar, it never does
/// until someone chooses.
#[test]
fn a_release_keeps_running_in_the_menu_bar_until_it_s_turned_off_and_a_checkout_s_build_doesn_t() {
    let release = protocol::Build::from_stamp(Some("1.2.3"), Some("45"));
    let checkout = protocol::Build::UNSTAMPED;
    assert!(release.stamped().is_some());

    assert!(kept(None, Some(release)), "a release");
    assert!(!kept(None, Some(checkout)), "a build from a checkout");
    assert!(!kept(None, None), "no place in the menu bar");
    assert!(!kept(Some(false), Some(release)));
    assert!(kept(Some(true), Some(checkout)));
}
