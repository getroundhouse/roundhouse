//! What a turn draws under a call's line: what went wrong, a denial, and what the call opens to.

use client_core::calls::{Failure, first_line};
use client_core::session_log::PromptState;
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
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::around::{Answer, Outcome};
use crate::rows::shown::Gather;
use crate::rows::tools::{Toggle, block};

/// The row of a prompt the hub wrote, such as an answer to a proposal or a follow's news: faint until the agent has it,
/// in `state`, and saying `why` under it, known by `id`, when it never got it. On its own row, spaced as a row of calls
/// is, so it reads as one of them.
pub(in crate::rows) fn hubs_prompt(
    line: impl IntoElement,
    state: PromptState,
    (id, why): (ElementId, &'static str),
    window: &Window,
    cx: &App,
) -> Div {
    let line = div().when(state != PromptState::Taken, |d| d.opacity(0.6)).child(line);
    let missed = (state == PromptState::Dropped).then(|| missed_prompt(id, why, window, cx));
    crate::rows::row().pb(look::Space::Small).child(line).children(missed)
}

pub(in crate::rows) fn missed_prompt(id: ElementId, why: &'static str, window: &Window, cx: &App) -> impl IntoElement {
    div().id(id).typeset(look::Type::Detail, window).text_color(look::colors(cx).text_faint).child(why).test_support()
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
    let failed = answer.and_then(Answer::failure);
    // The line under a failed call has room for the start of what went wrong, so opened, the call shows all of it.
    let whole_text = failed.map(|failed| failed.output).filter(|text| !line.shows_output && !text.trim().is_empty());
    let can_open = line.opens || whole_text.is_some();
    let whole = whole_text.filter(|_| toggle.open).map(|text| {
        let output = block::output(toggle, Text::Error, text, look::colors(cx).text_muted, window, cx);
        block::frame(cx).child(output)
    });
    let opened = if toggle.open && can_open { opened() } else { None };
    let (this, key, seq, fold, open) =
        (toggle.shared.this.clone(), toggle.key.clone(), toggle.seq, toggle.fold, toggle.open);
    let head = line.opens(can_open).open(open).placed_with(&toggle.shared.line_text).on_toggle(move |cx| {
        let _ = this.update(cx, |t, cx| t.set_open(seq, key.clone(), fold, !open, cx));
    });
    v_flex()
        .child(head)
        .when_some(failed, |d, failed| d.child(failure(&failed, window, cx)))
        .when_some(answer.and_then(denied), |d, denied| d.child(denial(denied, toggle, window, cx)))
        .children(whole)
        .children(opened)
        .into_any_element()
}

/// All of it, under the line, when what the call opens to doesn't show it already.
pub(in crate::rows) fn shown_failure(answer: Option<&Answer>, shows_output: bool, key: &ItemKey, gather: &mut Gather) {
    let failed = answer.and_then(Answer::failure).map(|failed| failed.output).filter(|text| !text.trim().is_empty());
    if let Some(text) = failed.filter(|_| !shows_output) {
        gather.inside(key, Fold::Output, |gather| gather.plain(key, Text::Error, &block::output_text(text)));
    }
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

fn denied(answer: &Answer) -> Option<&Denied> {
    if let Outcome::Denied(denied) = answer.outcome() { Some(denied) } else { None }
}

fn said(denied: &Denied) -> Option<&str> {
    denied.said.as_deref().map(str::trim).filter(|said| !said.is_empty()).map(first_line)
}

pub(in crate::rows) fn shown_denial(answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    if let Some(said) = answer.and_then(denied).and_then(said) {
        gather.plain(key, Text::Said, said);
    }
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
