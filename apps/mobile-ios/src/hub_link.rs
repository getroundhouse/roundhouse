use std::sync::Arc;

use client_core::link::{Connect, Link, Lost, Refused, Waits};
use client_core::records::Snapshot;
use client_core::{ClientError, Connection, Drafts, HearsStart, Hub, Introduction, OlderSide, RecordsFeed};
use client_dial::PairedHub;
use client_endpoint::{Pairing, Route};
use client_ui::{CouldntStart, HubStart, NeedsUpdating, couldnt_start, needs_updating};
use gpui_kit::{Context, Entity, Subscription, Task};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::model::WorkspaceStatus;
use tokio::runtime::Handle;

use crate::vault::Vault;

const CLIENT_NAME: &str = "roundhouse-ios";

/// How the app connects to a paired hub, which a test replaces to connect to a hub it starts, such as the gallery's.
pub(crate) type ConnectTo =
    Arc<dyn Fn(&PairedHub, &Pairing, Introduction) -> Result<Connection, ClientError> + Send + Sync>;

/// The vault supplies this phone's identity and private discovery keys.
pub(crate) fn over_the_network(runtime: Handle, vault: Arc<dyn Vault>) -> ConnectTo {
    Arc::new(move |hub, pairing, introduction| {
        let key = vault.key().map_err(|e| ClientError::NoKey(e.to_string()))?;
        client_dial::connect_as(&runtime, hub, &key.for_pairing(pairing.clone()), Route::Any, introduction)
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LinkState {
    Connecting,
    /// The hub is there, and can't be used until it has finished updating.
    Updating {
        percent: u8,
    },
    Ready,
    Unreachable(String),
    HubOlder(String),
    /// The last try failed in a way trying again can't fix, such as the hub not listing the phone's key, with what
    /// went wrong. The phone tries again only when it comes back to the front, so forgetting the hub and pairing again
    /// is the way on.
    Refused(String),
}

impl LinkState {
    /// How far the hub's update has got, as a percentage, while the phone waits for it.
    pub(crate) fn updated(&self) -> Option<u8> {
        match self {
            Self::Updating { percent } => Some(*percent),
            Self::Connecting | Self::Ready | Self::Unreachable(_) | Self::HubOlder(_) | Self::Refused(_) => None,
        }
    }
}

pub(crate) struct HubLink {
    paired: PairedHub,
    link: Link<Dialing>,
    /// The hub the link connects to, as every screen of it holds it: its records, and what's asked of it, kept over
    /// every connection.
    hub: Hub,
    state: LinkState,
    hub_start: Entity<HubStart>,
    drafts_from_elsewhere: Option<Task<()>>,
    _following: Task<()>,
    _hub_start_changed: Subscription,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Failure {
    HubOlder(String),
    Other(String),
}

impl Failure {
    fn of(hub: &PairedHub, error: &ClientError) -> Failure {
        if let ClientError::DidntStart(why) = error {
            let CouldntStart { heading, says } = couldnt_start(&hub.hub_name, Some(&hub.hub_name), why);
            return Failure::Other(format!("{heading}. {says}"));
        }
        let Some(older) = error.older_side() else { return Failure::Other(error.to_string()) };
        let NeedsUpdating { heading, says } = needs_updating(&hub.hub_name, "iPhone", None, &older);
        let why = format!("{heading}. {says}");
        match older {
            OlderSide::Hub { .. } => Failure::HubOlder(why),
            OlderSide::Client { .. } => Failure::Other(format!("{why} Update Roundhouse on this iPhone to reconnect.")),
        }
    }
}

/// The hub as the phone paired with it, which the link connects to as the app was given.
struct Dialing {
    hub: PairedHub,
    pairing: Pairing,
    connect: ConnectTo,
    hears_start: HearsStart,
}

impl Connect for Dialing {
    type Failure = Failure;
    type With = ();

    fn connect(&mut self) -> Result<(Connection, ()), Refused<Failure>> {
        let starting = Some(self.hears_start.clone());
        let introduction = Introduction { starting, ..Introduction::on(CLIENT_NAME, CLIENT_NAME) };
        (self.connect)(&self.hub, &self.pairing, introduction)
            .map(|client| (client, ()))
            .inspect_err(|error| {
                tracing::warn!(
                    name: "app.connection_failed",
                    incompatible = error.is_version_mismatch(),
                    unauthorized = error.is_unauthorized(),
                    retrying = !error.needs_a_person(),
                    "Couldn't connect to the hub"
                );
            })
            .map_err(|e| Refused::by(&e, Failure::of(&self.hub, &e)))
    }

    fn lost(&self, lost: &Lost) -> Failure {
        Failure::Other(lost.to_string())
    }
}

/// Ready ones only, since one being made, being archived or archived has nothing to open here.
pub(crate) fn listed(workspace: &WorkspaceRow) -> bool {
    workspace.status == WorkspaceStatus::Ready
}

#[derive(Clone)]
pub(crate) struct Ready {
    pub(crate) hub: Hub,
    pub(crate) feed: RecordsFeed,
}

impl HubLink {
    pub(crate) fn new(paired: PairedHub, pairing: Pairing, connect: ConnectTo, cx: &mut Context<Self>) -> HubLink {
        let waits = cx.default_global::<RetryWaits>().0;
        let (hub_start, hears_start) = HubStart::heard_by(cx);
        let hub_start_changed = cx.observe(&hub_start, |this, _, cx| this.link_changed(cx));
        let link = Link::start_waiting(Dialing { hub: paired.clone(), pairing, connect, hears_start }, waits);
        let changed = link.changed().clone();
        let following = cx.spawn(async move |this, cx| {
            while changed.recv_async().await.is_ok() {
                if this.update(cx, Self::link_changed).is_err() {
                    return;
                }
            }
        });
        let hub = link.hub();
        crate::diagnostics::attach(&paired.hub_key, &hub, cx);
        HubLink {
            paired,
            link,
            hub,
            state: LinkState::Connecting,
            hub_start,
            drafts_from_elsewhere: None,
            _following: following,
            _hub_start_changed: hub_start_changed,
        }
    }

    pub(crate) fn paired(&self) -> &PairedHub {
        &self.paired
    }

    pub(crate) fn hub(&self) -> &Hub {
        &self.hub
    }

    pub(crate) fn state(&self) -> &LinkState {
        &self.state
    }

    pub(crate) fn is_ready(&self) -> bool {
        self.state == LinkState::Ready
    }

    pub(crate) fn snapshot(&self) -> Option<Snapshot> {
        self.hub.records().map(|feed| feed.snapshot())
    }

    pub(crate) fn ready(&self) -> Option<Ready> {
        let feed = self.hub.records().filter(|_| self.is_ready())?;
        Some(Ready { hub: self.hub.clone(), feed })
    }

    /// A phone that slept may hold a connection that looks open but has gone.
    pub(crate) fn connect_now(&mut self, _: &mut Context<Self>) {
        self.link.connect_now();
    }

    /// Has the hub keep the drafts at once, rather than once typing pauses, since iOS may end an app in the background
    /// without a word.
    pub(crate) fn keep_drafts_now(&self) {
        // How it went isn't waited for: the app goes on as it was either way.
        drop(self.hub.drafts().flushed());
    }

    fn link_changed(&mut self, cx: &mut Context<Self>) {
        if self.link.take_connected().is_some() && self.drafts_from_elsewhere.is_none() {
            self.drafts_from_elsewhere = Some(show_drafts_from_elsewhere(&self.hub.drafts(), cx));
        }
        let was_ready = self.is_ready();
        let state = self.link.state();
        if !matches!(state, client_core::link::LinkState::Connecting(_)) {
            self.hub_start.update(cx, HubStart::forget);
        }
        self.state = match state {
            client_core::link::LinkState::Connecting(_) | client_core::link::LinkState::CatchingUp => {
                let updated = self.hub_start.read(cx).updated();
                updated.map_or(LinkState::Connecting, |percent| LinkState::Updating { percent })
            }
            client_core::link::LinkState::Ready => LinkState::Ready,
            client_core::link::LinkState::Waiting(Failure::HubOlder(why)) => LinkState::HubOlder(why),
            client_core::link::LinkState::Waiting(Failure::Other(why)) => LinkState::Unreachable(why),
            client_core::link::LinkState::Stopped(Failure::HubOlder(why) | Failure::Other(why)) => {
                LinkState::Refused(why)
            }
        };
        if self.is_ready() != was_ready {
            crate::diagnostics::connected(&self.paired.hub_key, self.is_ready(), cx);
        }
        // Following goes on whatever went wrong while it did, which nothing here shows.
        drop(self.link.take_errors());
        cx.notify();
    }
}

/// Draws again once no draft of this client's is on its way, so one made elsewhere, which waited behind it, shows.
fn show_drafts_from_elsewhere(drafts: &Drafts, cx: &mut Context<HubLink>) -> Task<()> {
    let caught_up = drafts.caught_up().clone();
    cx.spawn(async move |this, cx| {
        while caught_up.recv_async().await.is_ok() {
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
        }
    })
}

struct RetryWaits(Waits);

impl gpui_kit::Global for RetryWaits {}

impl Default for RetryWaits {
    fn default() -> Self {
        Self(Waits::EVERY_CLIENT)
    }
}

/// Sets the retry waits for links made from now on. Client-core waits by the system's clock, which a test can't move as
/// it can GPUI's timers.
#[cfg(any(test, feature = "testing"))]
pub fn the_retry_waits_are(waits: Waits, cx: &mut gpui_kit::App) {
    cx.set_global(RetryWaits(waits));
}

#[test]
fn a_failed_first_connection_logs_the_category_without_the_error_text() {
    let logs = telemetry_sdk::testing::Logs::capture();
    let paired = PairedHub { hub_key: "hub".into(), hub_name: String::new(), relay: None, direct: Vec::new() };
    let pairing = client_endpoint::Pairings::default().current(&paired.hub_key);
    let connect: ConnectTo = Arc::new(|_, _, _| Err(ClientError::NoKey("private details".into())));
    let hears_start = HearsStart::new(|_| {});
    let mut dial = Dialing { hub: paired, pairing, connect, hears_start };
    assert!(dial.connect().is_err());
    let events = logs.events();
    let failure = events.iter().find(|e| e["event"] == "app.connection_failed").unwrap();
    assert_eq!(failure["fields"]["retrying"], false);
    assert!(!logs.text().contains("private details"));
}
