use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, InteractiveElement as _, ParentElement as _, Styled as _, TestSupportExt as _, Window, div};
use look::{ButtonKind, ControlSize, Space};

use super::super::roundhouse_link::PublicAddress;
use super::super::rows;

/// What agents still need of the hub's public address before they can use a role. `has_role` is whether they'd be using
/// one now.
pub(super) fn needs(address: &PublicAddress, has_role: bool, window: &Window, cx: &App) -> Option<Div> {
    if !address.is_off() {
        return address.trouble(window, cx).map(|trouble| div().child(trouble));
    }
    let words = match (address.other_relays, has_role) {
        (true, _) => "AWS reaches your hub at its public address, which needs Roundhouse’s relays.",
        (false, true) => "Agents can’t get new credentials while this hub’s public address is off.",
        (false, false) => "AWS reaches your hub at its public address, part of Roundhouse Link.",
    };
    let words = if has_role { rows::problem(words, window, cx) } else { rows::small(words, window, cx) };
    let words = div().flex_1().min_w_0().child(words).id("aws-address-off").test_support();
    let refused = address.not_turned_on(cx).map(|why| rows::problem(why, window, cx));
    let line = h_flex().gap(Space::Large).child(words).children(turn_on(address, cx));
    Some(v_flex().gap(Space::Small).child(line).children(refused))
}

/// `None` on a hub that can't have one.
fn turn_on(address: &PublicAddress, cx: &App) -> Option<look::Button> {
    let switch = address.switch.clone()?;
    let button = look::button("turn-on-address", ButtonKind::Outlined, ControlSize::Regular, "Turn on");
    let button = button.off(switch.stale).waiting(switch.save.status(cx).is_waiting());
    Some(button.on_click(move |_, _, cx| switch.set(true, cx)))
}
