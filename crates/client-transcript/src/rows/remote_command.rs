//! A command on a connected computer, shown by where it ran and opened to what it printed and what the chat may still
//! run there.

use std::rc::Rc;

use ::transcript::calls::first_line;
use ::transcript::remote_command::{Went, finished, result, title, went};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString, Styled as _,
    Window, div,
};
use look::Typeset as _;
use protocol::client::reader::Command;
use protocol::short_text::nothing_hidden;

use super::computer::{COMMAND_ICON, ChatAccess, Opened, Review};
use super::line::{CallLine, call_line, drawn_with};
use super::tools::{Toggle, block};
use super::{denied_line, empty, failed_line, row};
use crate::find::Part;

/// `review` is how it stands with the person, while they're being asked.
pub(super) fn draw(
    command: &Command,
    review: Option<Review>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    // Its card says all of it.
    if review == Some(Review::Now) {
        return empty();
    }
    let start = first_line(&command.command);
    let line = call_line(toggle.line_id(), COMMAND_ICON, title(command))
        .when(!toggle.open && !start.is_empty(), |line| {
            line.marked_pill(start.to_owned(), toggle.marks(Part::Summary, start))
        })
        .when(review == Some(Review::Next), |line| line.note("Next for review"))
        .when_some(result(command).filter(|_| !toggle.open).map(str::to_owned), CallLine::set_apart)
        .copies(command.command.trim().to_owned());
    let under = match went(command) {
        Went::Well => None,
        Went::Denied => Some(denied_line(None, None::<Div>, window, cx)),
        Went::Badly(label, why) => Some(failed_line(label, &why, window, cx).into_any_element()),
    };
    let line = drawn_with(line, under, || opened(command, toggle, window, cx), toggle);
    row().pb(look::Space::Small).child(line).into_any_element()
}

fn opened(command: &Command, toggle: &Toggle, window: &Window, cx: &App) -> Div {
    let color = look::colors(cx).text;
    // Texts are placed in the order they're made.
    let ran = block::output(toggle, Part::Command, &nothing_hidden(&command.command), color, window, cx);
    let output = finished(command).map(|ended| {
        if ended.output.trim().is_empty() {
            return ("Output", nothing_printed(toggle, window, cx));
        }
        let called = if ended.truncated { "End of the output" } else { "Output" };
        (called, block::output(toggle, Part::Output, &ended.output, color, window, cx))
    });
    let (this, seq) = (toggle.shared.this.clone(), toggle.seq);
    let access = ChatAccess {
        id: toggle.key.element("access"),
        hub: toggle.shared.hub.clone(),
        chat: toggle.shared.session.clone(),
        device: command.on.id.clone(),
        computer: Some(command.on.name.clone().into()),
        changed: Rc::new(move |cx| {
            let _ = this.update(cx, |t, cx| t.remeasure(seq, cx));
        }),
    };
    let folder = command.folder.clone().map(SharedString::from);
    Opened { folder, command: ran, output, access: Some(access.into_any_element()) }.draw(window, cx)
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
