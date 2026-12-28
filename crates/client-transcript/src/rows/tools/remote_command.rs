//! A call about a command on a connected computer that came back without one, so no command has a row to say it.

use ::transcript::calls::{CommandCall, first_line, json};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Window};
use serde_json::Value;

use super::line::call_line;
use super::{Answer, Toggle, block, line};
use crate::find::Part;
use crate::rows::computer::COMMAND_ICON;
use crate::rows::failed_line;

pub(super) fn draw(
    call: &CommandCall,
    input: &Value,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let start = call.command().map(first_line).filter(|start| !toggle.open && !start.is_empty());
    let line = call_line(toggle.line_id(), COMMAND_ICON, call.title())
        .when_some(start, |line, start| line.marked_pill(start.to_owned(), toggle.marks(Part::Summary, start)));
    let opened = || {
        let asked = block::output(toggle, Part::Input, &json(input), look::colors(cx).text_muted, window, cx);
        block::frame(cx).child(asked)
    };
    let Some((label, why)) = call.failure() else {
        return line::drawn(line, answer, || Some(opened().into_any_element()), toggle, window, cx);
    };
    line::drawn_with(line, Some(failed_line(label, &why, window, cx).into_any_element()), opened, toggle)
}
