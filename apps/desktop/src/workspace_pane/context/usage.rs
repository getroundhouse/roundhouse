use std::f32::consts::TAU;

use client_core::records::Snapshot;
use gpui_kit::base::plot::shape::{Arc, ArcData};
use gpui_kit::{
    Anchor, App, Bounds, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, canvas, div, px, relative,
};
use look::HoverCard;
use protocol::client::account_limits::Heard;
use protocol::model::Account;

use super::super::WorkspacePane;
use super::super::composer::{Hub, Slot, middle};
use super::moving::Moves;
use super::{card, words};

/// As wide as a mark beside text.
const RING: Pixels = px(16.0);
const LINE: f32 = 2.0;
/// How tall a limit's bar is, on the grid, so the bars come to a whole number of pixels either side of the slot's
/// middle.
const LIMIT: Pixels = px(4.0);

/// Worked out once each time the pane is drawn, so the bars, their card and the ring's card agree on whether there are
/// any.
#[derive(Clone)]
pub(in super::super) struct Usage {
    pub(in super::super) account: Account,
    pub(in super::super) records: Snapshot,
    /// Every account's, as the hub last said them.
    pub(in super::super) heard: std::sync::Arc<Heard>,
    /// The account's that are drawn.
    pub(super) limits: Vec<crate::limits::Shown>,
    /// `None` with no account to move the chat to.
    pub(in super::super) moves: Option<Moves>,
    pub(super) chosen: Chosen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Chosen {
    /// Chosen by how much of its week the account had to spare.
    Automatically,
    /// The person, as a default or a move, or the agent's own login.
    Otherwise,
}

impl WorkspacePane {
    /// `None` until its agent has launched, when the hub couldn't tell whose account it is, and before the account's
    /// record has arrived.
    pub(in super::super) fn usage(&self, cx: &Context<Self>) -> Option<Usage> {
        let session = self.session()?;
        let records = self.shown.all().clone();
        let account = records.account(session.account.as_ref()?)?.clone();
        let heard = self.limits.0.heard();
        let limits = crate::limits::shown(heard.of(&account.id).0, look::now_ms(cx));
        let chosen = if session.placed_automatically { Chosen::Automatically } else { Chosen::Otherwise };
        Some(Usage { account, records, heard, limits, moves: self.moves(session, cx), chosen })
    }

    /// It's in muted text's colour however full it is, since amber and red already mean something. It says whose
    /// account it is only when no limits are drawn, since their card says it otherwise.
    pub(in super::super) fn context_ring(
        &self,
        usage: Option<&Usage>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Slot> {
        let session = self.session()?;
        let context = self.shown.all().context(session)?.clone();
        let usage = usage.filter(|usage| usage.limits.is_empty()).cloned();
        let used = context.used_fraction();
        // The whole slot is the ring's to point at, and what the card lines up with, so the ring's own square is as
        // big as the slot.
        let ring = middle().size(Slot::SIZE.height(window)).child(div().size(RING).child(ring(used, cx)));
        // Nor an agent that doesn't compact when asked.
        let asking = (self.hub != Hub::Away).then(|| session.asking_to_compact());
        let compacts = self.compacts().then(|| card::Compacts { pane: cx.weak_entity(), asking });
        // It holds a button, so it waits a moment for the pointer to cross the gap between the ring and the card.
        let hover =
            card_over(look::hover_card_with_a_button("context-hover"), ring).content(move |hold, window, cx| {
                card::context_card(&context, usage.as_ref(), hold, compacts.as_ref(), window, cx)
            });
        // Said in words too, since the ring alone says nothing to someone who can't see it.
        let said = format!("Context {} used", words::percent(used));
        Some(Slot::holding(div().id("context").role(Role::Status).aria_label(said).child(hover).test_support(), window))
    }

    /// They're bars and not a second ring, so the two can't be taken for each other, and in the ring's colour for the
    /// same reason.
    pub(in super::super) fn usage_bars(
        &self,
        usage: Option<&Usage>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Slot> {
        // Only beside a chat, as its agent's limits.
        self.session()?;
        let called = SharedString::from(words::usage_heading(self.agent().as_ref()).to_string());
        let usage = usage.filter(|usage| !usage.limits.is_empty())?.clone();
        let each: Vec<Bar> = usage
            .limits
            .iter()
            .map(|shown| Bar {
                left: f32::from(shown.left_percent) / 100.0,
                in_reserve: crate::limits::in_reserve(&usage.account, shown),
            })
            .collect();
        let least = each.iter().map(|bar| bar.left).reduce(f32::min)?;
        let bars = middle().size(Slot::SIZE.height(window)).child(bars(&drawn(&each), cx));
        // Said in words too, as the ring is. The least of them is the one that runs out first.
        let said = format!("{called} {} left", words::whole_percent(least));
        // It holds a button when the chat can be moved to another account, so it waits for the pointer to cross to it.
        let card = if usage.moves.is_some() { look::hover_card_with_a_button } else { look::hover_card };
        let hover = card_over(card("usage-hover"), bars)
            .content(move |hold, window, cx| card::usage_card(&usage, called.clone(), hold, window, cx));
        Some(Slot::holding(div().id("usage").role(Role::Status).aria_label(said).child(hover).test_support(), window))
    }
}

impl WorkspacePane {
    pub(in super::super) fn compact(&mut self, cx: &mut Context<Self>) {
        if let Some(transcript) = self.transcript() {
            transcript.update(cx, client_transcript::Transcript::compact);
        }
    }
}

/// Opens the card from the slot, with its right edge on the slot's, so it covers nothing in the bar.
pub(super) fn card_over(card: HoverCard, slot: Div) -> HoverCard {
    card.anchor(Anchor::BottomRight).trigger(slot)
}

/// Drawn at once, with nothing moving, since only a working agent moves anything.
fn ring(used: f32, cx: &App) -> impl IntoElement {
    let color = look::colors(cx).text_muted;
    canvas(
        |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| bounds,
        move |_, bounds, window, _| {
            let outer = bounds.size.width.min(bounds.size.height).as_f32() / 2.0;
            let arc = Arc::new().inner_radius(outer - LINE).outer_radius(outer);
            arc.paint(&ArcData::new(&(), 0, 1.0, 0.0, TAU), look::Strength::Medium.of(color), &bounds, window);
            if used > 0.0 {
                arc.paint(&ArcData::new(&(), 1, used, 0.0, used * TAU), color, &bounds, window);
            }
        },
    )
    .size_full()
}

/// They lie flat because two upright bars beside Send are a pause button.
fn bars(each: &[Bar], cx: &App) -> impl IntoElement {
    let colors = look::colors(cx);
    let (color, warning) = (colors.text_muted, colors.warning);
    let bar = move |bar: &Bar| {
        let fill = if bar.in_reserve { warning } else { color };
        let filled = div().h_full().w(relative(bar.left.clamp(0.0, 1.0))).rounded_full().bg(fill);
        div().w(RING).h(LIMIT).rounded_full().bg(look::Strength::Medium.of(color)).child(filled)
    };
    div().flex().flex_col().gap(between_limits(each.len())).children(each.iter().map(bar))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bar {
    /// From 0 to 1.
    left: f32,
    in_reserve: bool,
}

const MOST_BARS: usize = 5;

/// The bars to draw: every one when there are few enough, and otherwise those with the least left, which run out first,
/// in the order they came. An account can have a weekly limit for each of several models.
fn drawn(each: &[Bar]) -> Vec<Bar> {
    let mut least: Vec<usize> = (0..each.len()).collect();
    least.sort_by(|&a, &b| each[a].left.total_cmp(&each[b].left));
    least.truncate(MOST_BARS);
    least.sort_unstable();
    least.into_iter().map(|at| each[at]).collect()
}

/// Closer for four or five, so they fit a whole number of pixels either side of the slot's middle.
fn between_limits(bars: usize) -> Pixels {
    match bars {
        0..=3 => LIMIT,
        4 => px(2.0),
        _ => px(1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn however_many_limits_there_are_the_bars_fit_in_the_slot_on_whole_pixels_and_show_those_with_least_left(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let slot = cx.add_empty_window().update(|window, _| {
            look::Combination::COMPUTER.give_to(window);
            Slot::SIZE.height(window).as_f32()
        });
        for bars in 1..=u8::try_from(MOST_BARS).unwrap() {
            let between = between_limits(usize::from(bars)).as_f32();
            let tall = f32::from(bars) * LIMIT.as_f32() + f32::from(bars - 1) * between;
            let either_side = (slot - tall) / 2.0;
            assert!(either_side >= 0.0 && either_side.fract() == 0.0, "{bars} bars are {tall} px tall");
        }

        let drawn_of = |left: &[f32]| {
            let each: Vec<Bar> = left.iter().map(|&left| Bar { left, in_reserve: left < 0.25 }).collect();
            drawn(&each).into_iter().map(|bar| (bar.left, bar.in_reserve)).collect::<Vec<_>>()
        };
        assert_eq!(drawn_of(&[0.5, 0.9]), [(0.5, false), (0.9, false)]);
        let shown = drawn_of(&[0.3, 0.9, 0.1, 0.8, 0.5, 0.2, 0.7]);
        assert_eq!(
            shown,
            [(0.3, false), (0.1, true), (0.5, false), (0.2, true), (0.7, false)],
            "each keeping whether it's in reserve"
        );
    }
}
