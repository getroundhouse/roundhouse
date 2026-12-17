//! Plain values, so what shows for each kind of hub is tested without a menu bar.

use crate::app::{StoppedHub, UpdateTarget};
use crate::names::THIS_MACHINE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows", test, feature = "testing")),
    expect(dead_code, reason = "only a Mac's or Windows' item, or a test, tells of what's done with it")
)]
pub(crate) enum Heard {
    Opening,
    Chose(Choice),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Open,
    Start,
    Stop,
    Restart,
    Update,
    Quit,
}

/// Only a Mac's and Windows' items carry a choice by its number, which is built for tests everywhere.
#[cfg(any(target_os = "macos", target_os = "windows", test))]
impl Choice {
    const ALL: [Self; 6] = [Self::Open, Self::Start, Self::Stop, Self::Restart, Self::Update, Self::Quit];

    /// None is `0`, which Windows says when its menu closes with nothing chosen.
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

    pub(super) fn from_tag(tag: isize) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.tag() == tag)
    }
}

/// Whether what the menu shows is still being read, so an item whose menu can't change once it's open, as Windows'
/// can't, opens it once there's something to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reading {
    Underway,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Says(String),
    Does(Choice, String),
    Line,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ThisMac {
    /// The app is connecting to it, or starting it.
    Connecting,
    /// Running, and the app hasn't read its status yet, as when the menu first opens.
    Unread,
    /// The app's hub or a service's, and the app starts none in its place until someone starts it.
    Stopped(StoppedHub),
    /// The app couldn't start it.
    NotRunning,
    Running {
        hub: Hub,
        managed: Managed,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hub {
    pub(crate) version: String,
    /// Agents at work on what stopping the hub would cut short.
    pub(crate) agents: u32,
    pub(crate) other_clients: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Managed {
    App,
    Service(Option<ServiceUpdate>),
    ByHand,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ServiceUpdate {
    Offered(UpdateTarget),
    Updating(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Paired {
    pub(crate) name: String,
    /// How the app's connection to it stands, as the hub switcher says it, such as Offline.
    pub(crate) state: &'static str,
    /// The hub's version, known while the app is connected to it.
    pub(crate) version: Option<String>,
    pub(crate) agents: usize,
}

/// Quit Roundhouse last, as a Mac's menu bar items have it.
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

/// A service's hub is started where its manager starts it for whoever asks. One started by hand is its owner's, so the
/// item only says so.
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
                        ServiceUpdate::Offered(target) => {
                            Entry::Does(Choice::Update, format!("Update Hub to {}", target.version))
                        }
                        ServiceUpdate::Updating(next) => Entry::Says(format!("Updating to {next}…")),
                    }));
                }
                Managed::ByHand => entries.push(Entry::Says("Started by hand".to_string())),
            }
            entries
        }
    }
}

const SERVICE: &str = "Installed as a service";

fn agents(n: usize) -> String {
    match n {
        0 => "No agents at work".to_string(),
        1 => "1 agent at work".to_string(),
        n => format!("{n} agents at work"),
    }
}

/// Other than this app, which is always one.
fn other_clients(n: u32) -> String {
    match n {
        0 => "No other clients connected".to_string(),
        1 => "1 other client connected".to_string(),
        n => format!("{n} other clients connected"),
    }
}
