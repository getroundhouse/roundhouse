//! What Roundhouse runs for a hub outside its owner's infrastructure. A hub from before there was any has no page.

use client_ui::{CommandHandle, use_command, use_subscription};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, EntityId, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{BannerKind, ButtonKind, ControlSize, Space, Type, Typeset as _};
use protocol::client::roundhouse_link::{
    NoCertificate, PublicAddressStanding, PublicAddressStatus, RoundhouseLinkClient, TurningOnStep,
};

use super::hub_lists::{Preference, Switches};
use super::{Body, Control, Page, PageId, Setting, rows};

const ABOUT: &str = "Services that run on Roundhouse’s servers, outside your infrastructure. Traffic through them is end-to-end encrypted, so not even Roundhouse can read it. Roundhouse keeps minimal connection logs to prevent abuse. If your hub gets a public address, Roundhouse also keeps a permanent record of it and its certificate.";

/// How the hub's address is doing, followed while Settings shows.
pub(super) struct Followed {
    /// `None` until the hub has said.
    status: Option<PublicAddressStatus>,
    api: RoundhouseLinkClient,
    again: CommandHandle,
}

/// `None` leaves the hub without the page. `chosen` is whether the page is the one someone's on, which stays while
/// another hub is asked.
pub(super) fn follow(
    api: &RoundhouseLinkClient,
    settings: EntityId,
    chosen: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<Followed> {
    let key = format!("roundhouse-link-{settings}");
    let status = match use_subscription(key.clone(), api.public_address(), window, cx).current() {
        Ok(Some(status)) => Some((*status.value).clone()),
        Ok(None) | Err(rrpc::Error::Disconnected) if chosen => None,
        Ok(None) | Err(_) => return None,
    };
    Some(Followed { status, api: api.clone(), again: use_command(format!("{key}-again"), window, cx) })
}

pub(super) fn page(followed: Followed, switches: Option<&Switches>) -> Page {
    let switch = switches.map(|switches| switches.public_address.clone());
    // A hub says nothing of the switch when it can't have an address, and `None` is before it has said anything.
    let other_relays = switch.as_ref().is_some_and(Option::is_none);
    let relays = Setting {
        name: "Relays",
        does: "Help paired devices and workspaces on other machines reach your hub, with no ports to open.",
        control: Control::Relays { other_relays },
        status_box: None,
    };
    let address = Setting {
        name: "Public address",
        does: "A public HTTPS address for your hub, required by some Roundhouse Link features.",
        control: Control::PublicAddress(PublicAddress { other_relays, switch: switch.flatten(), followed }),
        status_box: None,
    };
    let body = Body::Settings { about: Some(ABOUT.into()), settings: vec![relays, address] };
    Page { id: PageId::RoundhouseLink, name: "Roundhouse Link".into(), icon: Lucide::Globe, body }
}

pub(super) struct PublicAddress {
    other_relays: bool,
    switch: Option<Preference>,
    followed: Followed,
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
    // Turning it off closes it in a moment, and until then the hub still says how it's doing.
    let on = row.switch.as_ref().is_some_and(|switch| switch.on);
    drawn.children(on.then(|| row.followed.standing(window, cx)).flatten()).into_any_element()
}

impl Followed {
    fn standing(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let status = self.status.as_ref()?;
        let (said, drawn) = match &status.standing {
            PublicAddressStanding::Unknown => return None,
            // It's off while the hub finishes what it was doing before it was turned on.
            PublicAddressStanding::Off | PublicAddressStanding::TurningOn => {
                let words = SharedString::from(turning_on(status.step));
                (words.clone(), vec![small(words, window, cx).into_any_element()])
            }
            PublicAddressStanding::On { hostname } => (hostname.clone().into(), vec![address(hostname, window, cx)]),
            PublicAddressStanding::Unreachable { hostname } => {
                let words = "This address isn’t answering. Your hub will keep checking it.";
                let banner = look::banner(BannerKind::Warning).child(words).answer(self.again("Check now", cx));
                let shown = [address(hostname, window, cx), banner.into_any_element()];
                (words.into(), shown.into_iter().chain(self.refused(cx)).collect())
            }
            PublicAddressStanding::NoCertificate { why } => {
                let words = SharedString::from(format!(
                    "Couldn’t get a certificate. {} Your hub will keep trying.",
                    no_certificate(*why)
                ));
                let banner = look::banner(BannerKind::Error).child(words.clone()).answer(self.again("Try now", cx));
                (words, [banner.into_any_element()].into_iter().chain(self.refused(cx)).collect())
            }
            PublicAddressStanding::Blocked => {
                let words = "Roundhouse has blocked this hub’s public address.";
                (words.into(), vec![look::banner(BannerKind::Error).child(words).into_any_element()])
            }
        };
        let standing = v_flex()
            .id("public-address-status")
            .role(Role::Status)
            .aria_label(said)
            .test_support()
            .gap(Space::Medium)
            .children(drawn);
        Some(standing.into_any_element())
    }

    /// Why the hub couldn't be asked, for as long as there's something to ask it.
    fn refused(&self, cx: &App) -> Option<AnyElement> {
        rows::refused("public-address-again", self.again.status(cx)).map(IntoElement::into_any_element)
    }

    /// Has the hub do now what it would do later. The button waits while the hub is at it, whoever asked.
    fn again(&self, words: &'static str, cx: &App) -> look::Button {
        let trying = self.status.as_ref().is_some_and(|status| status.trying) || self.again.status(cx).is_waiting();
        let (api, again) = (self.api.clone(), self.again.clone());
        look::button("public-address-again", ButtonKind::Quiet, ControlSize::Small, words)
            .waiting(trying)
            .on_click(move |_, _, cx| again.start("check the public address", api.try_public_address(), cx))
    }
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

fn small(words: impl Into<SharedString>, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(words.into())
}

/// The whole address, which wraps where there's no room for it on one line.
fn address(hostname: &str, window: &Window, cx: &App) -> AnyElement {
    let hostname = SharedString::from(hostname.to_owned());
    let copy = look::copy_button("copy-public-address", hostname.clone(), "Copy address", window, cx);
    h_flex()
        .gap(Space::Small)
        .child(div().min_w_0().typeset_code(window, cx).child(hostname))
        .child(copy)
        .into_any_element()
}
