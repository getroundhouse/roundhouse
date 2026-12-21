//! A call of the hub's browser, shown by what it did, as the hub summed it up, and opened to its input and what came
//! back, without the summary, which its line says.

use ::transcript::calls::Browser;
use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, IntoElement, Window};
use serde_json::Value;

use super::line::call_line;
use super::{Answer, Toggle, line, other};

pub(super) fn draw(
    browser: &Browser,
    input: &Value,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let line = call_line(toggle.line_id(), IconName::Globe, browser.line(answer.map(Answer::output)))
        .found(toggle)
        .shows_output(true);
    let opened = || Some(other::opened(input, answer, toggle, window, cx).into_any_element());
    line::drawn(line, answer, opened, toggle, window, cx)
}
