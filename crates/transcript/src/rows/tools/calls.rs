use client_core::calls::{Command, Only, ReadFile, Recorded, ToolCall, count};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement, Window};
use protocol::model::Seq;

use super::super::around::{Answer, BlockAround};
use super::super::line::call_line;
use super::super::shown::Gather;
use super::super::{InRow, Shared, line};
use super::output::Output;
use super::{
    advisor, agent, block, browser, command, files, image, notebook, other, patch, proposal, search, to_subagents, web,
};
use crate::find::{FindLook, Marks, Part as Text};
use crate::folds::Fold;
use crate::item_key::ItemKey;

pub(in super::super) struct Toggle<'a> {
    pub(in super::super) seq: Seq,
    pub(in super::super) key: &'a ItemKey,
    pub(in super::super) fold: Fold,
    pub(in super::super) open: bool,
    pub(in super::super) shared: &'a Shared,
    pub(in super::super) find: &'a FindLook,
    /// Where it is in its row, which says where its texts are placed among those that row draws.
    pub(in super::super) in_row: InRow,
}

impl<'a> Toggle<'a> {
    /// The ID of the call's line, which `line::drawn` draws.
    pub(in super::super) fn line_id(&self) -> ElementId {
        self.key.element("call")
    }

    /// For the block `drawing` is around.
    pub(in super::super) fn of(
        drawing: &'a BlockAround,
        seq: Seq,
        in_row: InRow,
        shared: &'a Shared,
        find: &'a FindLook,
    ) -> Self {
        Self { seq, key: &drawing.key, fold: drawing.fold, open: drawing.open, shared, find, in_row }
    }

    pub(in super::super) fn marks(&self, part: Text, text: &str) -> Marks {
        self.find.marks(&(self.key.clone(), part), text)
    }
}

/// Only a tool the API runs itself is ever recorded as dropped, and the advisor is the one such tool drawn
/// differently, so only it says so.
pub(in super::super) fn call(
    toggle: &Toggle,
    recorded: Recorded<'_>,
    drawing: &BlockAround,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let (reply, subagent) = (&drawing.reply, drawing.subagent.as_ref());
    let (answer, input) = (reply.result(), recorded.input());
    if recorded.changed_question(answer.and_then(Answer::success)) {
        return super::super::empty();
    }
    // Drawn from its proposal's record, which says it's the call that made it, whatever the tool's called.
    if let Some(made) = &drawing.proposal {
        return proposal::draw(made, toggle);
    }
    if let Some(answer) = answer
        && let Some(reply) = recorded.proposal_reply(answer.success())
    {
        return proposal::sent(reply, input, answer, toggle, window, cx);
    }
    if let Some(directed) = &drawing.directed {
        return other::directed(directed, input, answer, toggle, window, cx);
    }
    match ToolCall::read(recorded) {
        ToolCall::Command(command) => match only(&command, answer) {
            Some(Only::Reads(path)) => files::read(&ReadFile { path, lines: None }, answer, toggle, window, cx),
            Some(Only::Searches(search)) => search::draw(&search, answer, toggle, window, cx),
            None => command::draw(&command, answer, toggle, window, cx),
        },
        ToolCall::Read(file) => files::read(&file, answer, toggle, window, cx),
        ToolCall::Write(file) => files::write(&file, answer, toggle, window, cx),
        ToolCall::Edit(file) => files::edit(&file, answer, toggle, window, cx),
        ToolCall::Search(search) => search::draw(&search, answer, toggle, window, cx),
        ToolCall::Agent(call) => agent::draw(&call, answer, subagent, toggle, window, cx),
        ToolCall::ToSubagents(to) => to_subagents::draw(&to, answer, drawing.names.as_ref(), toggle, window, cx),
        ToolCall::Fetch(fetch) => web::fetch(&fetch, answer, toggle, window, cx),
        ToolCall::WebSearch(search) => web::search(&search, answer, toggle, window, cx),
        ToolCall::Browser(browser) => browser::draw(&browser, input, answer, toggle, window, cx),
        ToolCall::Advisor => advisor::draw(reply, toggle, window, cx),
        ToolCall::Patch(patch) => patch::draw(patch, answer, toggle, window, cx),
        ToolCall::NotebookEdit(edit) => notebook::draw(edit, answer, toggle, window, cx),
        ToolCall::MakeImage(made) => image::draw(made, answer, toggle, window, cx),
        ToolCall::Typed(call) => super::typed::draw(call, answer, toggle, window, cx),
        ToolCall::Other(other) => other::draw(&other, drawing.server.as_ref(), input, answer, toggle, window, cx),
    }
}

pub(in super::super) fn shown(key: &ItemKey, recorded: Recorded<'_>, drawing: &BlockAround, gather: &mut Gather) {
    let (reply, subagent) = (&drawing.reply, drawing.subagent.as_ref());
    let (answer, input) = (reply.result(), recorded.input());
    if recorded.changed_question(answer.and_then(Answer::success)) {
        return;
    }
    if drawing.directed.is_some() {
        other::shown_opened(input, answer, key, gather);
        line::shown_denial(answer, key, gather);
        return;
    }
    match ToolCall::read(recorded) {
        ToolCall::Command(command) => match only(&command, answer) {
            Some(Only::Reads(path)) => files::shown_read(&ReadFile { path, lines: None }, answer, key, gather),
            Some(Only::Searches(search)) => search::shown(&search, answer, key, gather),
            None => command::shown(&command, answer, key, gather),
        },
        ToolCall::Read(file) => files::shown_read(&file, answer, key, gather),
        ToolCall::Write(file) => files::shown_write(&file, answer, key, gather),
        ToolCall::Edit(file) => files::shown_edit(&file, answer, key, gather),
        ToolCall::Search(search) => search::shown(&search, answer, key, gather),
        ToolCall::Agent(call) => agent::shown(&call, answer, subagent, key, gather),
        ToolCall::ToSubagents(to) => to_subagents::shown(&to, answer, key, gather),
        ToolCall::Fetch(fetch) => web::shown_fetch(&fetch, answer, key, gather),
        ToolCall::WebSearch(search) => web::shown_search(&search, answer, key, gather),
        ToolCall::Browser(browser) => browser::shown(&browser, input, answer, key, gather),
        ToolCall::Advisor => advisor::shown(reply, key, gather),
        ToolCall::Patch(patch) => patch::shown(patch, answer, key, gather),
        ToolCall::NotebookEdit(edit) => notebook::shown(edit, answer, key, gather),
        ToolCall::MakeImage(made) => image::shown(made, answer, key, gather),
        ToolCall::Typed(call) => super::typed::shown(call, answer, key, gather),
        ToolCall::Other(other) => other::shown(&other, input, answer, key, gather),
    }
    line::shown_denial(answer, key, gather);
}

/// One that went on in the background is drawn as a command, since only a command's row says that.
fn only<'a>(command: &Command<'a>, answer: Option<&Answer>) -> Option<Only<'a>> {
    command.only.filter(|_| !answer.is_some_and(Answer::in_the_background))
}

/// Such as `10 lines`, `1 image`, or both, or `None` for nothing.
pub(in super::super) fn amount(lines: usize, images: usize) -> Option<String> {
    let lines = (lines > 0).then(|| count(lines, "line", "lines"));
    let images = (images > 0).then(|| count(images, "image", "images"));
    match (lines, images) {
        (Some(lines), Some(images)) => Some(format!("{lines} and {images}")),
        (lines, images) => lines.or(images),
    }
}

/// Draws a call's result in its own row, because its call isn't near it.
pub(in super::super) fn result(toggle: &Toggle, answer: &Answer, window: &Window, cx: &App) -> AnyElement {
    let (output, images) = (Output::of(answer), answer.images());
    let size = amount(output.lines(), images.len()).unwrap_or_else(|| count(0, "line", "lines"));
    let line = call_line(toggle.line_id(), IconName::CornerDownRight, "Output").note(size).shows_output(true);
    let opened = || {
        let color = look::colors(cx).text_muted;
        let frame = output.standalone(toggle, window, cx);
        let shown = output
            .draw(frame, toggle, color, window, cx)
            .when(!images.is_empty(), |d| d.child(block::images(images, window, cx)));
        Some(shown.into_any_element())
    };
    line::drawn(line, Some(answer), opened, toggle, window, cx)
}

pub(in super::super) fn shown_result(key: &ItemKey, answer: &Answer, gather: &mut Gather) {
    gather.inside(key, Fold::Output, |gather| Output::of(answer).shown(key, gather));
    line::shown_denial(Some(answer), key, gather);
}

#[cfg(test)]
mod tests {
    use super::amount;

    #[test]
    fn how_much_came_back_says_lines_images_or_both() {
        assert_eq!(amount(0, 0), None);
        assert_eq!(amount(10, 0).as_deref(), Some("10 lines"));
        assert_eq!(amount(0, 1).as_deref(), Some("1 image"));
        assert_eq!(amount(1, 2).as_deref(), Some("1 line and 2 images"));
    }
}
