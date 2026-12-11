//! Opened, what it said, or a line saying why there's nothing to read, so an open call always shows something.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Styled, TestSupportExt as _, Window, div,
};
use look::Typeset as _;

use super::line::{CallLine, call_line};
use super::{Answer, Reply, Toggle, block, line};
use crate::find::Part as Text;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;

const ENCRYPTED: &str = "The advisor's reply is encrypted, so only the agent can read it.";
/// Whether one is still on its way or its turn ended first. A reply has taken minutes.
const NO_REPLY: &str = "The advisor hasn't replied.";
const DROPPED: &str = "The advisor didn't reply, and the agent went on without it.";
const TITLE: &str = "Ask the advisor";
/// What a dropped call's line says, so closed, it reads apart from the call the agent then makes again.
const DROPPED_NOTE: &str = "No reply";
const EMPTY: &str = "The advisor's reply was empty.";

pub(super) fn draw(reply: &Reply, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let answer = reply.result();
    let advice = advice(answer);
    let start = advice.and_then(|advice| line::start_while_closed(advice, toggle.open));
    let line = call_line(toggle.line_id(), IconName::Lightbulb, TITLE)
        .copies(advice.unwrap_or(TITLE).to_string())
        .when_some(start, CallLine::summary)
        .when(matches!(reply, Reply::Dropped), |line| line.note(DROPPED_NOTE));
    let opened = || said(reply, advice, toggle, window, cx).map(|said| block::frame(cx).child(said).into_any_element());
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn shown(reply: &Reply, key: &ItemKey, gather: &mut Gather) {
    line::shown_failure(reply.result(), false, key, gather);
    if let Some(advice) = advice(reply.result()) {
        gather.inside(key, Fold::Output, |gather| gather.written(key, Text::Advice, advice));
    }
}

fn advice(answer: Option<&Answer>) -> Option<&str> {
    answer.and_then(Answer::success).map(str::trim).filter(|advice| !advice.is_empty())
}

/// A call that failed shows nothing here, since the line under it says what went wrong.
fn said(reply: &Reply, advice: Option<&str>, toggle: &Toggle, window: &Window, cx: &App) -> Option<AnyElement> {
    if let Some(advice) = advice {
        return Some(block::prose(toggle, Text::Advice, advice, window));
    }
    let (name, why) = match reply {
        Reply::Nothing => ("no-reply", NO_REPLY),
        Reply::Dropped => ("dropped", DROPPED),
        Reply::Result(answer) if answer.is_error => return None,
        Reply::Result(answer) if answer.encrypted => ("encrypted", ENCRYPTED),
        Reply::Result(_) => ("empty-reply", EMPTY),
    };
    let (id, muted) = (toggle.key.element(name), look::colors(cx).text_muted);
    Some(
        div()
            .id(id)
            .px(look::Space::Medium)
            .py(look::Space::Small)
            .typeset(look::Type::Body, window)
            .text_color(muted)
            .child(why)
            .test_support()
            .into_any_element(),
    )
}
