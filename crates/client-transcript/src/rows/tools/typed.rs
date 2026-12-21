use ::transcript::calls::typed;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};
use protocol::capability::calls::Call;

use super::line::{CallLine, call_line};
use super::{Answer, Toggle, block, line};
use crate::find::Part as Text;

pub(in crate::rows) const ICON: IconName = IconName::Wrench;

pub(super) fn draw(call: &Call, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let title = typed::title(call);
    let line =
        call_line(toggle.line_id(), ICON, title).when_some(typed::summary(call), CallLine::code).shows_output(true);
    // What came back, if anything: a failure that says nothing of what went wrong shows no more than its line does.
    let output = answer.and_then(Answer::details);
    let opened = || {
        // In the order they're shown, since a call nested in another's row has its texts placed in the order they're
        // made.
        let input = block::input(toggle, "", typed::input(call), window, cx);
        let output = output.map(|text| block::output(toggle, Text::Output, text, look::colors(cx).text, window, cx));
        let shown =
            block::frame(cx).child(input).when_some(output, |d, output| d.child(block::separator()).child(output));
        Some(shown.into_any_element())
    };
    line::drawn(line, answer, opened, toggle, window, cx)
}
