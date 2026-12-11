use client_core::calls::{Recorded, typed};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};
use protocol::capability::calls::Call;

use super::line::{CallLine, call_line};
use super::{Answer, Toggle, block, line};
use crate::find::Part as Text;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;

pub(in crate::rows) const ICON: IconName = IconName::Wrench;

pub(super) fn draw(call: &Call, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let title = typed::title(call);
    let line = call_line(toggle.line_id(), ICON, title)
        .when_some(Recorded::Typed(call).summary(), CallLine::code)
        .shows_output(true);
    // What came back, if anything: a failure that says nothing of what went wrong shows no more than its line does.
    let output = answer.and_then(Answer::text_beside_images).filter(|text| !text.trim().is_empty());
    let opened = || {
        // In the order they're shown, since a call nested in another's row has its texts placed in the order they're
        // made.
        let input = block::code(toggle, Text::Input, "", "", &typed::input(call), window, cx);
        let output = output.map(|text| block::output(toggle, Text::Output, text, look::colors(cx).text, window, cx));
        let shown =
            block::frame(cx).child(input).when_some(output, |d, output| d.child(block::separator()).child(output));
        Some(shown.into_any_element())
    };
    line::drawn(line, answer, opened, toggle, window, cx)
}

/// Its title is the app's words for its kind, so it isn't found, as any other tool's name isn't.
pub(super) fn shown(call: &Call, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    gather.inside(key, Fold::Output, |gather| {
        gather.plain(key, Text::Input, &typed::input(call));
        if let Some(text) = answer.and_then(Answer::text_beside_images) {
            gather.plain(key, Text::Output, &block::output_text(text));
        }
    });
}
