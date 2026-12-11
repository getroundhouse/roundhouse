//! The agent's own failures in a row, the same failure each time, as the hub says of each, are one card.

use client_core::tool_servers::ToolServerNames;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, IntoElement, ParentElement, Styled, TestSupportExt as _, Window, div,
};
use look::{IconSizing as _, Lined as _, Typeset as _};
use protocol::event::{FailureKind, RequestFailure};
use protocol::model::Seq;

use super::around::{Around, Started, Tries, Try};
use super::line::{self, CallLine, call_line};
use super::{Shared, from_blocks, own_turn, row};
use crate::find::{FindLook, Part};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::texts::{TextAt, Written};
use crate::transcript::Transcript;

/// Red, since it's where the agent stopped short, as an approval's card is amber since it waits on the person.
pub(super) fn card(
    seq: Seq,
    failure: &RequestFailure,
    around: &Around,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let tries = around.failures.card();
    let resets = failure.resets_at_ms.and_then(|at_ms| look::day_and_time(at_ms, cx));
    let head = look::card_heading(title(failure.kind)).mark(IconName::CircleX);
    let head = match tries.and_then(|tries| count(tries.times)) {
        Some(count) => head.after(count),
        None => head,
    };
    let head = match resets {
        Some(when) => head.end(format!("Resets {when}")),
        None => head,
    };
    let id = (ItemKey::Event(seq, 0), Part::FailedRequest);
    let words = from_blocks(
        &Written::found(TextAt::only(seq, 0), &id, find, &failure.message),
        crate::texts::Draws::default(),
        shared,
    );
    let words = div().typeset(look::Type::Body, window).text_color(colors.text_muted).child(words);
    let retry = around.retry.then(|| div().flex_none().child(retry_button(seq, shared)));
    // Retry sits at the bottom right, beside the CLI's words or, when there are any, the lines under them, whose rule
    // runs the card's width over it.
    let body = match tries.filter(|tries| tries.says_each()) {
        Some(tries) => v_flex().gap(look::Space::Small).child(words).child(
            h_flex()
                .items_end()
                .gap(look::Space::Large)
                .pt(look::Space::Small)
                .line_over_on(look::CardKind::Stopped, cx)
                .child(v_flex().flex_1().min_w_0().children(lines(
                    seq,
                    tries,
                    &around.tool_servers,
                    shared,
                    window,
                    cx,
                )))
                .children(retry),
        ),
        None => {
            h_flex().items_end().gap(look::Space::Large).child(div().flex_1().min_w_0().child(words)).children(retry)
        }
    };
    let card = look::card(look::CardKind::Stopped, look::CardWidth::Fills)
        .id(ItemKey::Event(seq, 0).element("failed-request"))
        .heading(head)
        .child(body);
    row().child(card).into_any_element()
}

/// By what would get past the failure, in words that fit any agent.
fn title(kind: FailureKind) -> &'static str {
    match kind {
        FailureKind::Limit => "Usage limit reached",
        FailureKind::SignIn => "Couldn't sign in",
        FailureKind::Account => "There's a problem with the account",
        FailureKind::Overloaded => "The model's API is overloaded",
        FailureKind::ServerError => "The model's API failed",
        FailureKind::Refused => "The model's API refused the request",
        FailureKind::Unknown => "The request to the model failed",
    }
}

fn count(times: u32) -> Option<AnyElement> {
    Some(look::badge(look::BadgeKind::Failure, how_many(times)?).into_any_element())
}

/// Twice reads better than a number, and once says nothing, since one card is one failure.
fn how_many(times: u32) -> Option<String> {
    match times {
        0 | 1 => None,
        2 => Some("Twice".to_string()),
        _ => Some(format!("{times} times")),
    }
}

/// The fold of the earlier tries, when there are more than it shows, then a line for what started each try it shows,
/// oldest first.
fn lines(
    seq: Seq,
    tries: &Tries,
    names: &ToolServerNames,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let earlier = tries.earlier();
    let fold = (earlier > 0).then(|| fold(seq, tries, earlier, shared, window, cx));
    let mut ix = 0;
    let mut next_id = || {
        ix += 1;
        ItemKey::Event(seq, ix - 1).element("failed-try")
    };
    let each = (tries.shown().iter())
        .flat_map(|one| lines_of(one, names, &mut next_id, cx))
        .map(|line| line.placed_with(&shared.line_text).into_any_element());
    fold.into_iter().chain(each).collect()
}

/// A subagent's has no Open button, which its call's line has. Each takes the next of `next_id`, in order.
fn lines_of(one: &Try, names: &ToolServerNames, next_id: &mut impl FnMut() -> ElementId, cx: &App) -> Vec<CallLine> {
    let at = look::day_and_time(one.at_ms, cx);
    let (icon, title) = match &one.started {
        Started::Tasks(ended) => {
            return ended.iter().map(|ended| own_turn::line(ended, names, at.as_deref(), next_id())).collect();
        }
        Started::Prompt => (IconName::MessageSquare, "Your prompt"),
        Started::Partway => (IconName::Activity, "Partway through the turn"),
        Started::ByItself => (IconName::CornerDownRight, "Picked up by itself"),
    };
    let line = call_line(next_id(), icon, title).opens(false);
    let Some(at) = at else { return vec![line.accessibility_label(title)] };
    let label = format!("{title}, {at}");
    vec![line.note(at).accessibility_label(label)]
}

fn fold(seq: Seq, tries: &Tries, earlier: usize, shared: &Shared, window: &Window, cx: &App) -> AnyElement {
    let (open, key) = (tries.open, tries.fold.clone());
    let chevron = if open { IconName::ChevronDown } else { IconName::ChevronRight };
    let text = format!("{earlier} earlier");
    let this = shared.this.clone();
    let id = key.element("failed-earlier");
    let toggle = move |cx: &mut App| {
        let _ = this.update(cx, |t, cx| t.set_open(seq, key.clone(), Fold::Earlier, !open, cx));
    };
    line::opening(id, text.clone().into(), open, toggle, window, cx)
        .text_color(look::colors(cx).text_muted)
        .child(Icon::new(chevron).flex_none().sized(line::ICON, window))
        .child(div().typeset(look::Type::Body, window).child(text))
        .test_support()
        .into_any_element()
}

/// The Retry button, which retries with whatever model the chat runs now.
fn retry_button(seq: Seq, shared: &Shared) -> look::Button {
    let this = shared.this.clone();
    look::button(
        ElementId::NamedInteger("retry".into(), seq.get()),
        look::ButtonKind::Edged,
        look::ControlSize::Large,
        "Retry",
    )
    .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        let _ = this.update(cx, Transcript::retry);
    })
}

#[cfg(test)]
mod tests {
    use super::how_many;

    #[test]
    fn the_count_says_twice_and_then_a_number() {
        assert_eq!(how_many(1), None, "once, which is any card");
        assert_eq!(how_many(2).as_deref(), Some("Twice"));
        assert_eq!(how_many(6).as_deref(), Some("6 times"));
    }
}
