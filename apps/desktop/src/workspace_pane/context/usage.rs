use std::f32::consts::TAU;
use std::time::Duration;

use client_core::records::Snapshot;
use gpui_kit::base::plot::shape::{Arc, ArcData};
use gpui_kit::{
    Anchor, App, Bounds, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, canvas, div, px, relative,
};
use look::HoverCard;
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
    pub(super) account: Account,
    pub(super) records: Snapshot,
    pub(super) in_reserve: bool,
    /// The account's, as a chat on this one's model shows them.
    pub(super) limits: crate::limits::InAChat,
    /// `None` with no account to move the chat to.
    pub(super) moves: Option<Moves>,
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
        let chat = self.controls()?;
        let records = self.shown.all().clone();
        let account = records.account(chat.agent.account.id.as_ref()?)?.clone();
        let heard = self.reads.tabs.as_ref()?.limits.heard();
        let now = look::now_ms(cx);
        let heard = heard.of(&account.id);
        let in_reserve = heard.in_reserve(account.reserve, now);
        let limits = crate::limits::in_a_chat(heard.0, Some(&chat.agent.selection.model), now);
        let chosen = if chat.agent.account.placed_automatically { Chosen::Automatically } else { Chosen::Otherwise };
        Some(Usage { account, records, in_reserve, limits, moves: self.moves(chat, cx), chosen })
    }

    /// A quiet agent may report nothing when a week resets or another login expires.
    pub(in super::super) fn watch_usage(&mut self, cx: &mut Context<Self>) {
        let now = look::now_ms(cx);
        let next = self.controls().and_then(|chat| {
            let account = chat.agent.account.id.as_ref()?;
            let heard = self.reads.tabs.as_ref()?.limits.heard();
            let resets = heard.of(account).0.iter().filter_map(|limit| limit.resets_at_ms);
            let ends = self
                .shown
                .all()
                .accounts()
                .filter(|a| a.login_agent == Some(chat.agent.selection.agent))
                .filter_map(|a| a.held_login?.ends_at_ms);
            resets.chain(ends).filter(|at| *at > now).min()
        });
        if self.usage_clock.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        self.usage_clock = next.map(|at| {
            let wait = Duration::from_millis(at.saturating_sub(now).unsigned_abs());
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |pane, cx| {
                    pane.usage_clock = None;
                    cx.notify();
                });
            });
            (at, task)
        });
    }

    /// It's in muted text's colour however full it is, since amber and red already mean something. It says whose
    /// account it is only when no limits are drawn, since their card says it otherwise.
    pub(in super::super) fn context_ring(
        &self,
        usage: Option<&Usage>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Slot> {
        let chat = self.controls()?;
        let context = self.shown.all().context(&chat.id)?.clone();
        let usage = usage.filter(|usage| usage.limits.watched.is_empty()).cloned();
        let used = context.used_fraction();
        // The whole slot is the ring's to point at, and what the card lines up with, so the ring's own square is as
        // big as the slot.
        let ring = middle().size(Slot::SIZE.height(window)).child(div().size(RING).child(ring(used, cx)));
        // Nor an agent that doesn't compact when asked.
        let asking = (self.hub != Hub::Away).then_some(chat.delivery.compacting);
        let compacts = self.compacts().then(|| card::Compacts { pane: cx.weak_entity(), asking });
        // It holds a button, so it waits a moment for the pointer to cross the gap between the ring and the card.
        let said = format!("Context {} used", words::percent(used));
        let hover = card_over(look::hover_card_with_a_button("context-hover"), ring)
            .dismissible()
            .on_focus(Role::Group, said.clone(), "Context details")
            .content(move |hold, window, cx| {
                card::context_card(&context, usage.as_ref(), hold, compacts.as_ref(), window, cx)
            });
        Some(Slot::holding(div().id("context").role(Role::Status).aria_label(said).child(hover).test_support(), window))
    }

    /// One bar for each of the chat's two limits, the primary over the secondary. Only a reserved week turns amber.
    pub(in super::super) fn usage_bars(
        &self,
        usage: Option<&Usage>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Slot> {
        // Only beside a chat, as its agent's limits.
        self.controls()?;
        let called = SharedString::from(words::usage_heading(self.agent().as_ref()).to_string());
        let usage = usage.filter(|usage| !usage.limits.watched.is_empty())?.clone();
        let each: Vec<Bar> = usage
            .limits
            .watched
            .iter()
            .map(|shown| Bar {
                left: f32::from(shown.left_percent) / 100.0,
                in_reserve: crate::limits::in_reserve(&usage.account, shown),
            })
            .collect();
        let least = each.iter().map(|bar| bar.left).reduce(f32::min)?;
        let bars = middle().size(Slot::SIZE.height(window)).child(bars(&each, cx));
        // Said in words too, as the ring is. The least of them is the one that runs out first.
        let said = format!("{called} {} left", words::whole_percent(least));
        // It holds a button when the chat can be moved to another account, so it waits for the pointer to cross to it.
        let card = if usage.moves.is_some() { look::hover_card_with_a_button } else { look::hover_card };
        let account = crate::names::called(&usage.records, &usage.account);
        let description = if usage.in_reserve {
            format!("{account} is using its weekly reserve. {}", client_ui::usage_card::RESERVE_NOTE)
        } else {
            account
        };
        let hover = card_over(card("usage-hover"), bars)
            .dismissible()
            .on_focus(Role::Group, said.clone(), description)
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
    div().flex().flex_col().gap(LIMIT).children(each.iter().map(bar))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bar {
    /// From 0 to 1.
    left: f32,
    in_reserve: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn one_bar_or_two_fit_in_the_slot_on_whole_pixels(cx: &mut gpui_kit::TestAppContext) {
        let slot = cx.add_empty_window().update(|window, _| {
            look::Combination::COMPUTER.give_to(window);
            Slot::SIZE.height(window).as_f32()
        });
        for bars in [1.0, 2.0] {
            let tall = bars * LIMIT.as_f32() + (bars - 1.0) * LIMIT.as_f32();
            let either_side = (slot - tall) / 2.0;
            assert!(either_side >= 0.0 && either_side.fract() == 0.0, "{bars} bars are {tall} px tall");
        }
    }
}
