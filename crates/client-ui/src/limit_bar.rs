//! The bar of how much is left of one of an account's limits.

use gpui_kit::component::h_flex;
use gpui_kit::{App, Div, ParentElement as _, Pixels, Styled as _, div, px, relative};
use protocol::model::Reserve;

pub const BAR_IN_A_CARD: Pixels = px(6.0);

/// Drawn at once, unlike the kit's bar, which glides to a new value. Once what's left is down to the reserve, it's in
/// the warning's colour, since a chat on it is spending what the person kept for themselves.
pub fn bar(left_percent: u8, reserve: Option<Reserve>, tall: Pixels, cx: &App) -> Div {
    let colors = look::colors(cx);
    let left = f32::from(left_percent.min(100)) / 100.0;
    let track = || div().h_full().rounded_full().bg(look::Strength::Soft.of(colors.text));
    let filled = |share: f32, fill| div().h_full().rounded_full().bg(fill).w(relative(share.clamp(0.0, 1.0)));
    let Some(reserve) = reserve else {
        return track().w_full().h(tall).child(filled(left, colors.text));
    };
    let fill = if reserve.reached_at(left_percent) { colors.warning } else { colors.text };
    let kept = f32::from(reserve.percent()) / 100.0;
    let rest = (kept < 1.0).then(|| track().flex_1().child(filled((left - kept) / (1.0 - kept), fill)));
    h_flex()
        .w_full()
        .h(tall)
        .gap(px(2.0))
        .child(track().w(relative(kept)).flex_shrink_0().child(filled(left / kept, fill)))
        .children(rest)
}
