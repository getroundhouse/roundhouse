use gpui_kit::component::v_flex;
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, px};
use look::{BannerKind, ButtonKind, ControlSize, Space, Type, Typeset as _};

use super::parts::{self, muted, setting};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AddressState {
    Off,
    TurningOn,
    On,
    /// It has its certificate, but the hub's request to it got no answer.
    Unreachable,
    /// The hub has no certificate and couldn't get one.
    Failed,
    /// Roundhouse blocked the hub.
    Blocked,
    /// The hub's machine names relays Roundhouse doesn't run, which the gateway can't reach it through.
    OtherRelays,
}

/// What Roundhouse runs for a hub.
pub(super) fn page(state: AddressState, window: &Window, cx: &App) -> Div {
    let about = "Services that run on Roundhouse’s servers, outside your infrastructure. Traffic through them is end-to-end encrypted, so not even Roundhouse can read it. Beyond your hub’s address and public key, Roundhouse keeps only minimal connection logs to prevent abuse.";
    let header = v_flex()
        .gap(Space::Small)
        .child(parts::title("Roundhouse Link", window).flex_none())
        .child(muted(about, cx).max_w(px(720.0)));
    let rows = v_flex().child(relays(state, window, cx)).child(address(state, window, cx));
    v_flex().w_full().gap(Space::Large).child(header).child(rows)
}

fn relays(state: AddressState, window: &Window, cx: &App) -> Div {
    let ours = state != AddressState::OtherRelays;
    let toggle = look::toggle("relays", ours).accessibility_label("Relays").off(true);
    let note = "Help paired devices and workspaces on other machines reach your hub, with no ports to open.";
    let why = if ours { "Always on for now." } else { "This hub uses the relays in ROUNDHOUSE_RELAYS instead." };
    setting("Relays", note, toggle, window, cx).child(muted(why, cx).typeset(Type::Detail, window))
}

fn address(state: AddressState, window: &Window, cx: &App) -> Div {
    let other_relays = state == AddressState::OtherRelays;
    let on = state != AddressState::Off && !other_relays;
    let toggle = look::toggle("public-address", on).accessibility_label("Public address").off(other_relays);
    let note = "A public HTTPS address for your hub, required by some Roundhouse Link features.";
    let row = setting("Public address", note, toggle, window, cx);
    match state {
        AddressState::Off => row,
        AddressState::OtherRelays => row.child(muted("Needs Roundhouse’s relays.", cx).typeset(Type::Detail, window)),
        AddressState::TurningOn => {
            row.child(muted("Getting a certificate. This can take a minute.", cx).typeset(Type::Detail, window))
        }
        AddressState::On => row.child(parts::address(window, cx)),
        AddressState::Unreachable => row.child(parts::address(window, cx)).child(
            look::banner(BannerKind::Warning)
                .child("This address isn’t answering. Your hub will keep checking it.")
                .answer(look::button("check", ButtonKind::Quiet, ControlSize::Small, "Check now")),
        ),
        AddressState::Failed => row.child(
            look::banner(BannerKind::Error)
                .child("Couldn’t get a certificate. Roundhouse’s certificate service didn’t respond. Your hub will keep trying.")
                .answer(look::button("retry", ButtonKind::Quiet, ControlSize::Small, "Try now")),
        ),
        AddressState::Blocked => row.child(
            look::banner(BannerKind::Error).child("Roundhouse has blocked this hub’s public address."),
        ),
    }
}
