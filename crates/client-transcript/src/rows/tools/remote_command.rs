//! A command on a connected computer, shown by where it ran and opened to what it printed and what the chat may still
//! run there.

use std::rc::Rc;

use ::transcript::calls::{RemoteCommand, Went, first_line};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _, Window, div,
};
use look::Typeset as _;
use protocol::model::DeviceId;
use protocol::short_text::nothing_hidden;

use super::super::around::OnComputer;
use super::line::{CallLine, call_line};
use super::{Toggle, block, line};
use crate::find::Part;
use crate::rows::computer::{COMMAND_ICON, ChatAccess, Opened, Review};
use crate::rows::{denied_line, empty, failed_line};

pub(super) fn draw(
    command: &RemoteCommand,
    on: Option<&OnComputer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let review = on.and_then(|on| on.review);
    if review == Some(Review::Now) {
        return empty();
    }
    let title = command.title(on.and_then(|on| on.name.as_deref()), review.is_some());
    let start = first_line(command.command());
    let line = call_line(toggle.line_id(), COMMAND_ICON, title)
        .when(!toggle.open && !start.is_empty(), |line| {
            line.marked_pill(start.to_owned(), toggle.marks(Part::Summary, start))
        })
        .when(review == Some(Review::Next), |line| line.note(Review::NEXT_WORDS))
        .when_some(command.result().filter(|_| !toggle.open).map(str::to_owned), CallLine::set_apart)
        .copies(command.command().to_owned());
    let under = match command.went() {
        Went::Well => None,
        Went::Denied => Some(denied_line(None, None::<Div>, window, cx)),
        Went::Badly(label, why) => Some(failed_line(label, &why, window, cx).into_any_element()),
    };
    line::drawn_with(line, under, || opened(command, toggle, window, cx), toggle)
}

fn opened(command: &RemoteCommand, toggle: &Toggle, window: &Window, cx: &App) -> Div {
    let color = look::colors(cx).text;
    // In the order they're shown, since a command nested in another call's row has its texts placed in the order
    // they're made.
    let ran = block::output(toggle, Part::Command, &nothing_hidden(command.command()), color, window, cx);
    let output = command.output().and_then(|printed| {
        if printed.trim().is_empty() {
            return command.has_ended().then(|| ("Output", nothing_printed(toggle, window, cx)));
        }
        let called = if command.is_truncated() { "End of the output" } else { "Output" };
        Some((called, block::output(toggle, Part::Output, &printed, color, window, cx)))
    });
    let access = command.computer().map(|device| {
        let (this, seq) = (toggle.shared.this.clone(), toggle.seq);
        ChatAccess {
            id: toggle.key.element("access"),
            hub: toggle.shared.hub.clone(),
            chat: toggle.shared.session.clone(),
            device: DeviceId::from(device.to_owned()),
            computer: command.computer_name().map(|name| name.to_owned().into()),
            changed: Rc::new(move |cx| {
                let _ = this.update(cx, |t, cx| t.remeasure(seq, cx));
            }),
        }
        .into_any_element()
    });
    Opened { folder: command.folder().map(|folder| folder.to_owned().into()), command: ran, output, access }
        .draw(window, cx)
}

/// Not selectable, so a copy never takes it for output.
fn nothing_printed(toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    div()
        .id(toggle.key.element("no-output"))
        .px(look::Space::Medium)
        .py(look::Space::Small)
        .typeset_code(window, cx)
        .text_color(look::colors(cx).text_faint)
        .child("No output")
        .into_any_element()
}
