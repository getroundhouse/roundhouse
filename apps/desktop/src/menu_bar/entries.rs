//! What the item's menu lists, from how this machine's hub stands and who manages it, and the hub the window shows when
//! it's a paired one. Plain values, so what shows for each kind of hub is tested without a menu bar.

use crate::app::StoppedHub;
use crate::names::THIS_MACHINE;

/// What's done with the item: its menu opening, which has the app read how the hub stands, or one of its entries
/// chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows", test, feature = "testing")),
    expect(dead_code, reason = "only a Mac's or Windows' item, or a test, tells of what's done with it")
)]
pub(crate) enum Heard {
    Opening,
    Chose(Choice),
}

/// An entry that does something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Brings the window back.
    Open,
    /// Starts this machine's hub when it isn't running: the app's own, or a service's that its manager starts for
    /// whoever asks.
    Start,
    /// Stops this machine's hub, when it's the app's own, and starts none until asked.
    Stop,
    /// Restarts this machine's hub, when it's the app's own.
    Restart,
    /// Has this machine's hub, installed as a service, update itself to the release it found.
    Update,
    /// Quits the app for good.
    Quit,
}

/// Only a Mac's and Windows' items carry a choice by its number, which is built for tests everywhere.
#[cfg(any(target_os = "macos", target_os = "windows", test))]
impl Choice {
    const ALL: [Self; 6] = [Self::Open, Self::Start, Self::Stop, Self::Restart, Self::Update, Self::Quit];

    /// The number the menu's entry carries, which says which it is when it's chosen. None is `0`, which Windows says
    /// when its menu closes with nothing chosen, and which an entry carries until it's given another.
    pub(super) fn tag(self) -> isize {
        match self {
            Self::Open => 1,
            Self::Start => 2,
            Self::Stop => 3,
            Self::Restart => 4,
            Self::Update => 5,
            Self::Quit => 6,
        }
    }

    /// The choice an entry carrying `tag` stands for, or `None` for one that isn't any, such as `0`.
    pub(super) fn from_tag(tag: isize) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.tag() == tag)
    }
}

/// Whether this machine's hub's status, which the menu reads as it opens, has been read yet, so an item whose menu
/// can't change once it's open, as Windows' can't, opens it once there's something to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reading {
    Underway,
    Done,
}

/// One line of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// Says how something stands, greyed out, since it does nothing.
    Says(String),
    /// Does what the choice says, under this name.
    Does(Choice, String),
    /// A line across, between groups.
    Line,
}

/// How this machine's hub stands, as the app last saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ThisMac {
    /// The app is connecting to it, or starting it.
    Connecting,
    /// Running, and the app hasn't read its status yet, as when the menu first opens.
    Unread,
    /// Stopped, the app's own or a service's, and the app starts none in its place until someone starts it.
    Stopped(StoppedHub),
    /// It isn't running, and the app couldn't start it.
    NotRunning,
    Running {
        hub: Hub,
        managed: Managed,
    },
}

/// What a running hub says of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hub {
    pub(crate) version: String,
    /// Agents at work on what stopping the hub would cut short.
    pub(crate) agents: u32,
    /// Clients connected other than this app.
    pub(crate) other_clients: u32,
}

/// Who manages this machine's hub, which says what the item offers to do with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Managed {
    /// The app, which started it because it needed one, and may stop and restart it.
    App,
    /// The machine's service manager, which keeps it running, with the update it found, if it found one.
    Service(Option<ServiceUpdate>),
    /// Whoever started it by hand, so it's theirs to stop.
    ByHand,
}

/// A newer release a hub installed as a service has found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ServiceUpdate {
    /// Found, and not asked for yet, which the hub updates to when asked.
    Offered(String),
    /// What it's updating to.
    Updating(String),
}

/// The paired hub the window shows, by what the app sees of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Paired {
    pub(crate) name: String,
    /// How the app's connection to it stands, as the hub switcher says it, such as Offline.
    pub(crate) state: &'static str,
    /// Its version, while the app is connected to it.
    pub(crate) version: Option<String>,
    /// Its agents at work, as its chats say.
    pub(crate) agents: usize,
}

/// The menu: this machine's hub, with what can be done with it, then the paired hub the window shows, if it shows one,
/// then Open Roundhouse, and Quit Roundhouse last, as a Mac's menu bar items have it.
pub(crate) fn entries(this_mac: &ThisMac, paired: Option<&Paired>) -> Vec<Entry> {
    let mut entries = this_macs(this_mac);
    if let Some(paired) = paired {
        entries.push(Entry::Line);
        entries.push(Entry::Says(format!("{}: {}", paired.name, paired.state)));
        entries.extend(paired.version.iter().map(|version| Entry::Says(format!("Version {version}"))));
        entries.push(Entry::Says(agents(paired.agents)));
    }
    entries.extend([
        Entry::Line,
        Entry::Does(Choice::Open, "Open Roundhouse".to_string()),
        Entry::Line,
        Entry::Does(Choice::Quit, "Quit Roundhouse".to_string()),
    ]);
    entries
}

/// How this machine's hub stands, and what the app may do with it: stop or restart its own, update a service's, and
/// start either when it isn't running, a service's where its manager starts it for whoever asks. One started by hand is
/// its owner's, so the item only says so.
fn this_macs(this_mac: &ThisMac) -> Vec<Entry> {
    let says = |state: &str| Entry::Says(format!("{THIS_MACHINE}'s hub: {state}"));
    let does = |choice, name: &str| Entry::Does(choice, name.to_string());
    match this_mac {
        ThisMac::Connecting => vec![says("Connecting…")],
        ThisMac::Unread => vec![says("Running")],
        ThisMac::Stopped(stopped) => {
            let mut entries = vec![says("Stopped")];
            if let StoppedHub::Service(_) = stopped {
                entries.push(Entry::Says(SERVICE.to_string()));
            }
            entries.extend(stopped.can_start().then(|| does(Choice::Start, "Start Hub")));
            entries
        }
        ThisMac::NotRunning => vec![says("Not running"), does(Choice::Start, "Start Hub")],
        ThisMac::Running { hub, managed } => {
            let mut entries = vec![
                says("Running"),
                Entry::Says(format!("Version {}", hub.version)),
                Entry::Says(agents(usize::try_from(hub.agents).unwrap_or(usize::MAX))),
                Entry::Says(other_clients(hub.other_clients)),
            ];
            match managed {
                Managed::App => entries.extend([does(Choice::Stop, "Stop Hub"), does(Choice::Restart, "Restart Hub")]),
                Managed::Service(update) => {
                    entries.push(Entry::Says(SERVICE.to_string()));
                    entries.extend(update.as_ref().map(|update| match update {
                        ServiceUpdate::Offered(next) => Entry::Does(Choice::Update, format!("Update Hub to {next}")),
                        ServiceUpdate::Updating(next) => Entry::Says(format!("Updating to {next}…")),
                    }));
                }
                Managed::ByHand => entries.push(Entry::Says("Started by hand".to_string())),
            }
            entries
        }
    }
}

/// What the menu says of a hub installed as a service.
const SERVICE: &str = "Installed as a service";

/// "No agents at work", "1 agent at work" or "2 agents at work".
fn agents(n: usize) -> String {
    match n {
        0 => "No agents at work".to_string(),
        1 => "1 agent at work".to_string(),
        n => format!("{n} agents at work"),
    }
}

/// How many other clients are connected, such as the app on a phone, since this app is always one.
fn other_clients(n: u32) -> String {
    match n {
        0 => "No other clients connected".to_string(),
        1 => "1 other client connected".to_string(),
        n => format!("{n} other clients connected"),
    }
}
