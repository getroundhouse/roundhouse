//! What Roundhouse runs for a hub outside its owner's infrastructure. A hub from before there was any has no page.

use client_ui::{CommandHandle, use_command, use_subscription};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, EntityId, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{ButtonKind, ControlSize, Space};
use protocol::client::roundhouse_link::{
    NoCertificate, PublicAddressStanding, PublicAddressStatus, RoundhouseLinkClient, TurningOnStep,
};

use super::copyable::with_copy;
use super::hub_lists::{Preference, Switches};
use super::rows::small;
use super::{Body, Control, Page, PageId, Setting, rows};

const ABOUT: &str = "Services that run on Roundhouse’s servers, outside your infrastructure. Traffic through them is end-to-end encrypted, so not even Roundhouse can read it. Roundhouse keeps minimal connection logs to prevent abuse. If your hub gets a public address, Roundhouse also keeps a permanent record of it and its certificate.";

/// How the hub's address is doing, followed while Settings shows.
#[derive(Clone)]
struct Followed {
    /// `None` until the hub has said.
    status: Option<PublicAddressStatus>,
    api: RoundhouseLinkClient,
    again: CommandHandle,
}

/// `None` for a hub that can't have one, which has no page for it. `chosen` is whether someone's on a page that shows
/// it, which stays while another hub is asked.
pub(super) fn follow(
    api: &RoundhouseLinkClient,
    switches: Option<&Switches>,
    settings: EntityId,
    chosen: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<PublicAddress> {
    let key = format!("roundhouse-link-{settings}");
    let status = match use_subscription(key.clone(), api.public_address(), window, cx).current() {
        Ok(Some(status)) => Some((*status.value).clone()),
        Ok(None) | Err(rrpc::Error::Disconnected) if chosen => None,
        Ok(None) | Err(_) => return None,
    };
    let followed = Followed { status, api: api.clone(), again: use_command(format!("{key}-again"), window, cx) };
    let switch = switches.map(|switches| switches.public_address.clone());
    // A hub says nothing of the switch when it can't have an address, and `None` is before it has said anything.
    let other_relays = switch.as_ref().is_some_and(Option::is_none);
    Some(PublicAddress { other_relays, switch: switch.flatten(), followed })
}

pub(super) fn page(address: PublicAddress) -> Page {
    let relays = Setting {
        name: "Relays",
        does: "Help paired devices and workspaces on other machines reach your hub, with no ports to open.",
        control: Control::Relays { other_relays: address.other_relays },
        status_box: None,
    };
    let address = Setting {
        name: "Public address",
        does: "A public HTTPS address for your hub, required by some Roundhouse Link features.",
        control: Control::PublicAddress(address),
        status_box: None,
    };
    let body = Body::Settings { about: Some(ABOUT.into()), settings: vec![relays, address] };
    Page { id: PageId::RoundhouseLink, name: "Roundhouse Link".into(), icon: Lucide::Globe, body }
}

#[derive(Clone)]
pub(super) struct PublicAddress {
    pub(super) other_relays: bool,
    pub(super) switch: Option<Preference>,
    followed: Followed,
}

impl PublicAddress {
    /// Turning it off closes it in a moment, and until then the hub still says how it's doing.
    pub(super) fn is_on(&self) -> bool {
        self.switch.as_ref().is_some_and(|switch| switch.on)
    }

    /// Not until the hub has said.
    pub(super) fn is_off(&self) -> bool {
        self.switch.as_ref().map_or(self.other_relays, |switch| !switch.on)
    }

    pub(super) fn hostname(&self) -> Option<&str> {
        self.is_on().then(|| self.followed.hostname()).flatten()
    }

    /// Whether it's on and doesn't work, for more than as long as it takes to turn on.
    pub(super) fn is_broken(&self) -> bool {
        self.is_on() && self.followed.is_broken()
    }

    /// Why the hub didn't turn it on when someone last asked.
    pub(super) fn not_turned_on(&self, cx: &App) -> Option<String> {
        self.switch.as_ref()?.save.status(cx).failure().map(str::to_owned)
    }

    /// What's left to happen before it works, or why it doesn't.
    pub(super) fn trouble(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let (said, drawn) = self.is_on().then(|| self.followed.trouble(window, cx)).flatten()?;
        Some(status(said, drawn))
    }
}

/// They can't be turned off yet.
pub(super) fn relays(setting: &Setting, other_relays: bool, window: &Window, cx: &App) -> AnyElement {
    let toggle = look::toggle(setting.name, !other_relays).accessibility_label(setting.name).off(true);
    let why =
        if other_relays { "This hub uses the relays in ROUNDHOUSE_RELAYS instead." } else { "Always on for now." };
    rows::setting(setting.name, setting.does, toggle, window, cx)
        .child(note("relays-note", why, window, cx))
        .into_any_element()
}

pub(super) fn public_address(setting: &Setting, row: &PublicAddress, window: &Window, cx: &App) -> AnyElement {
    let drawn = rows::hub_switch(setting, row.switch.as_ref(), window, cx);
    if row.other_relays {
        return drawn.child(note("public-address-note", "Needs Roundhouse’s relays.", window, cx)).into_any_element();
    }
    let hostname = row.hostname();
    let trouble = row.is_on().then(|| row.followed.trouble(window, cx)).flatten();
    let said = trouble.as_ref().map(|(said, _)| said.clone()).or_else(|| hostname.map(|name| name.to_owned().into()));
    let address = |name: &str| with_copy("copy-public-address", name.to_owned(), "Copy address", window, cx);
    let shown = hostname.map(|name| address(name).into_any_element()).into_iter();
    let shown = shown.chain(trouble.into_iter().flat_map(|(_, drawn)| drawn)).collect();
    drawn.children(said.map(|said| status(said, shown))).into_any_element()
}

impl Followed {
    fn hostname(&self) -> Option<&str> {
        match &self.status.as_ref()?.standing {
            PublicAddressStanding::On { hostname } | PublicAddressStanding::Unreachable { hostname } => Some(hostname),
            PublicAddressStanding::Off
            | PublicAddressStanding::TurningOn
            | PublicAddressStanding::NoCertificate { .. }
            | PublicAddressStanding::Blocked
            | PublicAddressStanding::Unknown => None,
        }
    }

    fn is_broken(&self) -> bool {
        self.status.as_ref().is_some_and(|status| match status.standing {
            PublicAddressStanding::Unreachable { .. }
            | PublicAddressStanding::NoCertificate { .. }
            | PublicAddressStanding::Blocked => true,
            PublicAddressStanding::Off
            | PublicAddressStanding::TurningOn
            | PublicAddressStanding::On { .. }
            | PublicAddressStanding::Unknown => false,
        })
    }

    /// In words for an assistive app, and as it's drawn.
    fn trouble(&self, window: &Window, cx: &App) -> Option<(SharedString, Vec<AnyElement>)> {
        let status = self.status.as_ref()?;
        Some(match &status.standing {
            PublicAddressStanding::On { .. } | PublicAddressStanding::Unknown => return None,
            // It's off while the hub finishes what it was doing before it was turned on.
            PublicAddressStanding::Off | PublicAddressStanding::TurningOn => {
                let words = SharedString::from(turning_on(status.step));
                (words.clone(), vec![small(words, window, cx).into_any_element()])
            }
            PublicAddressStanding::Unreachable { .. } => {
                let words = "Your hub’s public address isn’t answering. The hub will keep checking it.";
                (words.into(), self.can_try_again(words.into(), "Check now", window, cx))
            }
            PublicAddressStanding::NoCertificate { why } => {
                let words = SharedString::from(format!(
                    "Couldn’t get a certificate. {} Your hub will keep trying.",
                    no_certificate(*why)
                ));
                (words.clone(), self.can_try_again(words, "Try now", window, cx))
            }
            PublicAddressStanding::Blocked => {
                let words = "Roundhouse has blocked this hub’s public address.";
                (words.into(), vec![rows::problem(words, window, cx).into_any_element()])
            }
        })
    }

    /// With why the hub couldn't be asked, if it couldn't.
    fn can_try_again(&self, why: SharedString, again: &'static str, window: &Window, cx: &App) -> Vec<AnyElement> {
        let why = div().flex_1().min_w_0().child(rows::problem(why, window, cx));
        let line = h_flex().gap(Space::Large).child(why).child(self.again(again, cx));
        let refused = self.again.status(cx).failure().map(|why| {
            rows::problem(why.to_owned(), window, cx).id("public-address-not-asked").test_support().into_any_element()
        });
        [line.into_any_element()].into_iter().chain(refused).collect()
    }

    /// Has the hub do now what it would do later. The button waits while the hub is at it, whoever asked.
    fn again(&self, words: &'static str, cx: &App) -> look::Button {
        let trying = self.status.as_ref().is_some_and(|status| status.trying) || self.again.status(cx).is_waiting();
        let (api, again) = (self.api.clone(), self.again.clone());
        look::button("public-address-again", ButtonKind::Outlined, ControlSize::Regular, words)
            .waiting(trying)
            .on_click(move |_, _, cx| again.start("check the public address", api.try_public_address(), cx))
    }
}

fn status(said: SharedString, drawn: Vec<AnyElement>) -> AnyElement {
    v_flex()
        .id("public-address-status")
        .role(Role::Status)
        .aria_label(said)
        .test_support()
        .gap(Space::Medium)
        .children(drawn)
        .into_any_element()
}

fn turning_on(step: Option<TurningOnStep>) -> &'static str {
    match step {
        Some(TurningOnStep::Certificate) => "Getting a certificate. This can take a minute.",
        Some(TurningOnStep::Dns) => "Waiting for DNS.",
        Some(TurningOnStep::Check) => "Checking that it works.",
        Some(TurningOnStep::Unknown) | None => "Turning on. This can take a minute.",
    }
}

fn no_certificate(why: NoCertificate) -> &'static str {
    match why {
        NoCertificate::NoAnswer => "Roundhouse’s certificate service is unavailable.",
        NoCertificate::Clock => "The clock on your hub’s computer is wrong.",
        NoCertificate::TooManyNewHubs => "Too many new hubs on this network have asked today.",
        NoCertificate::NoMoreCertificates => "Let’s Encrypt isn’t giving out more for now.",
        NoCertificate::Unknown => "Your hub’s log says why.",
    }
}

fn note(id: &'static str, words: &'static str, window: &Window, cx: &App) -> impl IntoElement {
    small(words, window, cx).id(id).role(Role::Label).aria_label(words).test_support()
}
