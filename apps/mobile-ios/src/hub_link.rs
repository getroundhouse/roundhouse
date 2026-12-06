use std::sync::Arc;

use crate::vault::Vault;
use client_core::link::{Connect, Link, Lost, Refused, Waits};
use client_core::records::Snapshot;
use client_core::{ClientError, Connection, Drafts, Hub, OlderSide, RecordsFeed};
use client_dial::PairedHub;
use client_endpoint::Route;
use client_ui::{NeedsUpdating, needs_updating};
use gpui_kit::{Context, Task};
use protocol::model::{Workspace, WorkspaceStatus};

const CLIENT_NAME: &str = "roundhouse-ios";

/// How the app connects to a paired hub, which a test replaces to connect to a hub it starts, such as the gallery's.
pub(crate) type ConnectTo = Arc<dyn Fn(&PairedHub) -> Result<Connection, ClientError> + Send + Sync>;

/// Connects as the app does on a phone: through the hub's relay, by the phone's key from the vault.
pub(crate) fn over_the_network(vault: Arc<dyn Vault>) -> ConnectTo {
    Arc::new(move |hub| {
        let key = vault.key().map_err(|e| ClientError::NoKey(e.to_string()))?;
        client_dial::connect(hub, &key, Route::Any, CLIENT_NAME)
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LinkState {
    Connecting,
    Ready,
    Unreachable(String),
    HubOlder(String),
    /// The last try failed in a way trying again can't fix, such as the hub not listing the phone's key, with what
    /// went wrong. The phone tries again only when it comes back to the front, so forgetting the hub and pairing again
    /// is the way on.
    Refused(String),
}

pub(crate) struct HubLink {
    paired: PairedHub,
    link: Link<Dialing>,
    /// The hub the link connects to, as every screen of it holds it: its records, and what's asked of it, kept over
    /// every connection.
    hub: Hub,
    state: LinkState,
    drafts_from_elsewhere: Option<Task<()>>,
    _following: Task<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Failure {
    HubOlder(String),
    Other(String),
}

impl Failure {
    fn of(hub: &PairedHub, error: &ClientError) -> Failure {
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
    connect: ConnectTo,
}

impl Connect for Dialing {
    type With = ();
    type Failure = Failure;

    fn connect(&mut self) -> Result<(Connection, ()), Refused<Failure>> {
        (self.connect)(&self.hub).map(|client| (client, ())).map_err(|e| Refused::by(&e, Failure::of(&self.hub, &e)))
    }

    fn lost(&self, lost: &Lost) -> Failure {
        Failure::Other(lost.to_string())
    }
}

/// Ready ones only, since one being made, being archived or archived has nothing to open here.
pub(crate) fn listed(workspace: &Workspace) -> bool {
    workspace.status == WorkspaceStatus::Ready
}

#[derive(Clone)]
pub(crate) struct Ready {
    pub(crate) hub: Hub,
    pub(crate) feed: RecordsFeed,
}

impl HubLink {
    pub(crate) fn new(paired: PairedHub, connect: ConnectTo, cx: &mut Context<Self>) -> HubLink {
        let waits = cx.default_global::<RetryWaits>().0;
        let link = Link::start_waiting(Dialing { hub: paired.clone(), connect }, waits);
        let changed = link.changed().clone();
        let following = cx.spawn(async move |this, cx| {
            while changed.recv_async().await.is_ok() {
                if this.update(cx, Self::link_changed).is_err() {
                    return;
                }
            }
        });
        let hub = link.hub();
        HubLink { paired, link, hub, state: LinkState::Connecting, drafts_from_elsewhere: None, _following: following }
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
        self.state = match self.link.state() {
            client_core::link::LinkState::Connecting(_) | client_core::link::LinkState::CatchingUp => {
                LinkState::Connecting
            }
            client_core::link::LinkState::Ready => LinkState::Ready,
            client_core::link::LinkState::Waiting(Failure::HubOlder(why)) => LinkState::HubOlder(why),
            client_core::link::LinkState::Waiting(Failure::Other(why)) => LinkState::Unreachable(why),
            client_core::link::LinkState::Stopped(Failure::HubOlder(why) | Failure::Other(why)) => {
                LinkState::Refused(why)
            }
        };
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

#[cfg(test)]
mod tests {
    use protocol::client::{ApiError, CLIENT_PROTOCOL_VERSION, HubRefusing};
    use protocol::versions::Versions;

    use super::*;

    fn refused_by_a_hub_speaking(version: u32) -> ClientError {
        let hub = HubRefusing { version: "0.9.0".to_string(), speaks: Versions::only(version) };
        ApiError::versions_differ("refused", hub).into()
    }

    /// The phone has no update of the app to offer, so it says to update it, and waits until it comes back to the
    /// front, while it keeps trying a hub that's the older side.
    #[spec_link::spec("hubs/connecting.md", "when-the-app-is-the-older-side-the-desktop-app-offers-to-update-itself")]
    #[test]
    fn a_phone_older_than_its_hub_says_to_update_roundhouse_on_the_iphone() {
        let hub = PairedHub { hub_name: "Studio".into(), hub_key: "key".into(), relay: None, direct: vec![] };

        let newer = Failure::of(&hub, &refused_by_a_hub_speaking(CLIENT_PROTOCOL_VERSION + 1));
        let older = Failure::of(&hub, &refused_by_a_hub_speaking(CLIENT_PROTOCOL_VERSION - 1));

        let Failure::Other(why) = newer else { panic!("{newer:?}") };
        assert!(why.ends_with("Update Roundhouse on this iPhone to reconnect."), "{why}");
        assert!(matches!(older, Failure::HubOlder(_)), "{older:?}");
    }
}
