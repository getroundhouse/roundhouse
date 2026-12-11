//! A call of the hub's browser, shown by what it did, as the hub summed it up, and opened to its input and what came
//! back, without the summary, which its line says.

use client_core::calls::Browser;
use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, IntoElement, Window};
use serde_json::Value;

use super::line::call_line;
use super::{Answer, Toggle, line, other};
use crate::find::Part as Text;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;

pub(super) fn draw(
    browser: &Browser,
    input: &Value,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let line = call_line(toggle.line_id(), IconName::Globe, said(browser, answer)).found(toggle).shows_output(true);
    let opened = || Some(other::opened(input, answer, toggle, window, cx).into_any_element());
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn shown(browser: &Browser, input: &Value, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    gather.plain(key, Text::Title, &said(browser, answer));
    other::shown_opened(input, answer, key, gather);
}

fn said(browser: &Browser, answer: Option<&Answer>) -> String {
    browser.line(answer.map(|answer| answer.output.as_ref()))
}
