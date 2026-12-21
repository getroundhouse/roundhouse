use std::time::Duration;

use card::TurnCard;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    Anchor, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Styled, TestSupportExt as _, Window,
    div,
};
use look::{IconSizing as _, Typeset as _};
use protocol::client::reader::{Body, Item};
use protocol::event::TurnOutcome;
use protocol::model::SessionId;

use super::super::around::{Around, Heard};
use super::super::{empty, marked_line, muted_line, row, turn_times};
use super::words::{self, Moment};
use super::{cache, card};
use crate::find::{FindLook, Marks, Part};
use crate::item_key::ItemKey;
use crate::read_aloud::{ReadAloud, TurnToRead};

/// A finished one's copy button copies what the agent said last, its `result`, which the button before it reads aloud
/// where the app can, and resting the pointer on what it says shows the turn's card.
pub(in super::super) fn line(
    ended: &Item,
    session: &SessionId,
    around: &Around,
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let (agent, cache, heard) = (around.agent.clone(), around.cache.as_ref(), around.heard);
    // The compaction or failed request already says how its turn ended.
    let Body::TurnEnded {
        only_compacted: false,
        request_failed: false,
        outcome,
        result,
        errors,
        duration_ms,
        started_at_ms,
        models,
        tokens,
        reroutes,
        ..
    } = &ended.body
    else {
        return empty();
    };
    match outcome {
        TurnOutcome::Cancelled => muted_line("Stopped", window, cx),
        TurnOutcome::Error => match errors.first() {
            Some(error) => {
                let marks = find.marks(&(ItemKey::Event(ended.order.id.seq, 0), Part::TurnError), error);
                marked_line(error.clone(), &marks, colors.stopped, window)
            }
            None => marked_line("The turn failed".to_string(), &Marks::default(), colors.stopped, window),
        },
        TurnOutcome::Success | TurnOutcome::Unknown => {
            let (started_at_ms, took_ms) = timed(ended.recorded_at_ms, *started_at_ms, *duration_ms);
            let card = TurnCard {
                agent,
                models: models.clone(),
                reroutes: reroutes.clone(),
                tokens: *tokens,
                cache: cache.map(|cache| cache.cache.clone()),
            };
            let mark = cache.and_then(|cache| cache::on_the_line(cache, cx));
            let took = took_ms.map(|ms| turn_times::took(Duration::from_millis(ms)));
            let result = result.as_deref().filter(|_| !around.partial_body);
            let ending = Ending { result, card, started_at_ms, took, mark, heard };
            finished(ended, session, ending, window, cx)
        }
    }
}

/// A start after the end is no start. The time is by the hub's clock where it said when the turn started, which is what
/// the working line counts by, so the time doesn't jump when the turn ends.
fn timed(ended_at_ms: i64, started_at_ms: Option<i64>, duration_ms: Option<u64>) -> (Option<i64>, Option<u64>) {
    let started_at_ms = started_at_ms.filter(|started| *started <= ended_at_ms);
    let took_ms = started_at_ms.and_then(|started| u64::try_from(ended_at_ms.checked_sub(started)?).ok());
    (started_at_ms, took_ms.or(duration_ms))
}

struct Ending<'a, M> {
    result: Option<&'a str>,
    card: TurnCard,
    started_at_ms: Option<i64>,
    took: Option<String>,
    mark: Option<M>,
    heard: Option<Heard>,
}

/// Resting the pointer on how long it took, when it ended or the mark shows the turn's card.
fn finished(
    ended: &Item,
    session: &SessionId,
    ending: Ending<'_, impl IntoElement>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let Ending { result, card, started_at_ms, took, mark, heard } = ending;
    let ended_at_ms = ended.recorded_at_ms;
    let when = look::day_and_time(ended.recorded_at_ms, cx);
    let said = took.clone().into_iter().chain(when).collect::<Vec<_>>().join(" · ");
    // It only shows something while the pointer rests on it, so it keeps the arrow. The card prefers to open above
    // the time to leave the composer clear.
    // The mark is part of what the card opens from, since the card says what it means.
    let said = h_flex()
        .id(ItemKey::Event(ended.order.id.seq, 0).element("turn-end"))
        .gap(look::Space::XSmall)
        .child(said)
        .children(mark);
    let said = said.test_support();
    let said = look::hover_card(ItemKey::Event(ended.order.id.seq, 0).element("turn-card"))
        .anchor(Anchor::BottomCenter)
        .trigger(said)
        .content(move |_, window, cx| {
            let times = Moment::at(ended_at_ms, cx).map(|ended| {
                let started = started_at_ms.and_then(|at_ms| Moment::at(at_ms, cx));
                words::times(started.as_ref(), &ended, took.clone())
            });
            card.card(times, window, cx)
        });
    // The buttons are taller than the text. They're centred on the line without making the line taller, so the line
    // sits where any other muted line would.
    let on_the_line = |button| div().flex().items_center().h_0().child(button);
    let result = result.filter(|text| !text.trim().is_empty());
    let turn = TurnToRead { session: session.clone(), ended: ended.order.id.seq };
    let read = result.and_then(|text| ReadAloud::button(&turn, text, cx)).map(on_the_line);
    let copy = result.map(|text| {
        let id = ItemKey::Event(ended.order.id.seq, 0).element("copy-reply");
        on_the_line(look::copy_button(id, text.to_string(), "Copy final message", window, cx).into_any_element())
    });
    let heard = heard.map(|heard| {
        let icon = Icon::new(heard.icon()).sized(look::IconSize::Small, window);
        h_flex().gap(look::Space::XSmall).child(icon).child(format!("{} ·", heard.words()))
    });
    let line = h_flex()
        .gap(look::Space::XSmall)
        .typeset(look::Type::Detail, window)
        .text_color(look::colors(cx).text_faint)
        .children(heard)
        .child(said)
        .children(read)
        .children(copy);
    row().child(line).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::timed;

    #[test]
    fn a_turn_is_timed_by_the_hubs_clock_where_the_hub_said_when_it_started() {
        assert_eq!(timed(1_600, Some(100), Some(1_400)), (Some(100), Some(1_500)));
        assert_eq!(timed(1_600, Some(1_600), Some(1_400)), (Some(1_600), Some(0)));
        assert_eq!(timed(1_600, None, Some(1_400)), (None, Some(1_400)), "an end that doesn't say");
        assert_eq!(timed(1_600, None, None), (None, None));
    }

    #[test]
    fn a_start_after_the_end_is_no_start_for_the_line_or_the_card() {
        assert_eq!(timed(1_600, Some(1_700), Some(1_400)), (None, Some(1_400)));
    }
}
