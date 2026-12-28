//! What a turn draws under a call's line: what went wrong, a denial, and what the call opens to.

use ::transcript::calls::{Failure, said};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div,
};
use look::{IconSizing as _, Typeset as _};
use protocol::event::Denied;

use super::CallLine;
use super::frame::{ICON, frame};
use crate::find::{self, Part as Text};
use crate::rows::around::{Answer, Outcome, Standing};
use crate::rows::tools::{Toggle, block};

/// The row of a prompt the hub wrote, such as an answer to a proposal or a follow's news: faint until the agent has it,
/// with a note under it, known by `id`, that says `never_got` when it never did. On its own row, spaced as a row of
/// calls is, so it reads as one of them.
pub(in crate::rows) fn hubs_prompt(
    line: impl IntoElement,
    standing: &Standing,
    (id, never_got): (ElementId, &'static str),
    window: &Window,
    cx: &App,
) -> Div {
    let line = div().when(standing.faint(), |d| d.opacity(0.6)).child(line);
    let note = standing.note(never_got).map(|note| prompt_note(id, note, window, cx));
    crate::rows::row().pb(look::Space::Small).child(line).children(note)
}

pub(in crate::rows) fn prompt_note(id: ElementId, note: SharedString, window: &Window, cx: &App) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(note.clone())
        .typeset(look::Type::Detail, window)
        .text_color(look::colors(cx).text_faint)
        .child(note)
        .test_support()
}

/// `opened` is asked only while the call's open, after what went wrong is made, since a call nested in another's row
/// has its texts placed in the order they're made.
pub(in crate::rows) fn drawn(
    line: CallLine,
    answer: Option<&Answer>,
    opened: impl FnOnce() -> Option<AnyElement>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    // The later turn can already announce the outcome. Keep the launch line as
    // recorded and include that later result when inspecting the call.
    let outcome = toggle.background.filter(|_| toggle.open).and_then(|task| task.outcome);
    let line = line.when_some(outcome, |line, outcome| line.task_outcome(crate::rows::own_turn::how_it_ended(outcome)));
    let failed = answer.and_then(Answer::failure);
    // The line under a failed call has room for the start of what went wrong, so opened, the call shows all of it.
    let whole_text = failed.map(|failed| failed.output).filter(|text| !line.shows_output && !text.trim().is_empty());
    let can_open = line.opens || whole_text.is_some();
    let whole = whole_text.filter(|_| toggle.open).map(|text| {
        let output = block::output(toggle, Text::Error, text, look::colors(cx).text_muted, window, cx);
        block::frame(cx).child(output)
    });
    let opened = if toggle.open && can_open { opened() } else { None };
    head(line.opens(can_open), toggle)
        .when_some(failed, |d, failed| d.child(failure(&failed, window, cx)))
        .when_some(answer.and_then(denied), |d, denied| d.child(denial(denied, toggle, window, cx)))
        .children(whole)
        .children(opened)
        .into_any_element()
}

/// As [`drawn`], for a call whose own answer says how it went, which `under` says in the line under it.
pub(in crate::rows) fn drawn_with(
    line: CallLine,
    under: Option<AnyElement>,
    opened: impl FnOnce() -> Div,
    toggle: &Toggle,
) -> AnyElement {
    head(line, toggle).children(under).children(toggle.open.then(opened)).into_any_element()
}

fn head(line: CallLine, toggle: &Toggle) -> Div {
    let (this, key, seq, fold, open) =
        (toggle.shared.this.clone(), toggle.key.clone(), toggle.seq, toggle.fold, toggle.open);
    v_flex().child(line.open(open).placed_with(&toggle.shared.line_text).on_toggle(move |cx| {
        let _ = this.update(cx, |t, cx| t.set_open(seq, key.clone(), fold, !open, cx));
    }))
}

fn failure(failure: &Failure, window: &Window, cx: &App) -> AnyElement {
    failed_line(failure.label(), failure.message, window, cx).into_any_element()
}

/// Red, with `label` and the start of what went wrong, such as under a call that failed.
pub(crate) fn failed_line(label: impl Into<SharedString>, message: &str, window: &Window, cx: &App) -> Div {
    let error_colour = look::colors(cx).error;
    frame(window)
        .child(Icon::new(IconName::CircleX).flex_none().sized(ICON, window).text_color(error_colour))
        .child(div().flex_none().text_color(error_colour).child(label.into()))
        .when(!message.is_empty(), |d| d.child(look::pill(look::PillKind::Failure, message.to_string())))
}

fn denied<'a>(answer: &'a Answer) -> Option<&'a Denied> {
    if let Outcome::Denied(denied) = answer.outcome() { Some(denied) } else { None }
}

fn denial(denied: &Denied, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let said = said(denied);
    let words = said.map(|said| find::marked(said.to_string().into(), &toggle.marks(Text::Said, said), &[], None));
    denied_line(said, words, window, cx)
}

/// Quiet, since it's what they chose: Denied, and what they `said` with it, which `words` draws.
pub(crate) fn denied_line(
    said: Option<&str>,
    words: Option<impl IntoElement>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let muted = colors.text_muted;
    frame(window)
        .id("call-denied")
        .role(Role::Label)
        .aria_label(said.map_or_else(|| "Denied".to_string(), |said| format!("Denied: {said}")))
        .child(Icon::new(IconName::CircleX).flex_none().sized(ICON, window).text_color(colors.text_faint))
        .child(div().flex_none().text_color(muted).child("Denied"))
        .when_some(words, |d, words| {
            d.child(div().min_w_0().overflow_hidden().text_ellipsis().text_color(muted).child(words))
        })
        .test_support()
        .into_any_element()
}
