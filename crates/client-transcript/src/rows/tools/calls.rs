use ::transcript::calls::command::{Presentation, presentation};
use ::transcript::calls::{Browser, Looks, Other, RemoteCommand, changed_question, count, proposal_reply, typed};
use ::transcript::output::Output;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement, Window};
use protocol::capability::calls::Call;
use protocol::capability::calls::call::Command;
use protocol::client::reader::Background;
use protocol::model::Seq;

use super::super::around::{Answer, BlockAround};
use super::super::line::call_line;
use super::super::{InRow, Shared, line};
use super::{
    advisor, agent, block, browser, command, files, image, notebook, other, output, patch, proposal, remote_command,
    search, to_subagents, web,
};
use crate::find::{FindLook, Marks, Part as Text};
use crate::folds::Fold;
use crate::item_key::ItemKey;

pub(in super::super) struct Toggle<'a> {
    pub(in super::super) seq: Seq,
    pub(in super::super) key: &'a ItemKey,
    pub(in super::super) background: Option<&'a Background>,
    pub(in super::super) fold: Fold,
    pub(in super::super) excerpt: bool,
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
        Self {
            seq,
            background: drawing.background.as_ref(),
            key: &drawing.key,
            fold: drawing.fold,
            excerpt: drawing.excerpt,
            open: drawing.open,
            shared,
            find,
            in_row,
        }
    }

    pub(in super::super) fn marks(&self, part: Text, text: &str) -> Marks {
        self.find.marks(&(self.key.clone(), part), text)
    }
}

/// Only a tool the API runs itself is ever recorded as dropped, and the advisor is the one such tool drawn
/// differently, so only it says so.
pub(in super::super) fn call(
    toggle: &Toggle,
    call: &Call,
    drawing: &BlockAround,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let (reply, subagent) = (&drawing.reply, drawing.subagent.as_ref());
    let (answer, input) = (reply.result(), typed::raw_input(call));
    if changed_question(call, answer.and_then(Answer::success)) {
        return super::super::empty();
    }
    // Drawn from its proposal's record, which says it's the call that made it, whatever the tool's called.
    if let Some(made) = &drawing.proposal {
        return proposal::draw(made, toggle);
    }
    if let Some(answer) = answer
        && let Some(reply) = proposal_reply(call, answer.success())
    {
        return proposal::sent(reply, input, answer, toggle, window, cx);
    }
    if let Some(directed) = &drawing.directed {
        return other::directed(directed, input, answer, toggle, window, cx);
    }
    match call {
        Call::Command(cmd) => ran(cmd, answer, drawing, toggle, window, cx),
        Call::Read(file) => files::read(&file.path, file.lines.as_ref(), answer, toggle, window, cx),
        Call::ViewImage(view) => files::read(&view.path, None, answer, toggle, window, cx),
        Call::Write(file) => files::write(file, answer, toggle, window, cx),
        Call::Edit(file) => files::edit(file, answer, toggle, window, cx),
        Call::Search(s) => search::draw(Looks::InFiles, &s.pattern, s.path.as_deref(), answer, toggle, window, cx),
        Call::FindFiles(s) => search::draw(Looks::ForNames, &s.pattern, s.path.as_deref(), answer, toggle, window, cx),
        Call::Subagent(start) => agent::draw(start, answer, subagent, toggle, window, cx),
        Call::MessageSubagent(_) | Call::WaitForSubagents(_) | Call::StopSubagent(_) => {
            to_subagents::draw(call, answer, drawing.names.as_ref(), toggle, window, cx)
        }
        Call::Fetch(fetch) => web::fetch(fetch, answer, toggle, window, cx),
        Call::WebSearch(search) => web::search(search, answer, toggle, window, cx),
        Call::Mcp { .. } if let Some(browser) = Browser::of(call) => {
            browser::draw(&browser, input, answer, toggle, window, cx)
        }
        Call::Mcp { .. } if let Some(command) = RemoteCommand::of(call, answer) => {
            remote_command::draw(&command, drawing.on_computer.as_ref(), toggle, window, cx)
        }
        Call::Advisor => advisor::draw(reply, toggle, window, cx),
        Call::Patch(patch) => patch::draw(patch, answer, toggle, window, cx),
        Call::NotebookEdit(edit) => notebook::draw(edit, answer, toggle, window, cx),
        Call::GenerateImage(made) => image::draw(made, answer, toggle, window, cx),
        Call::Mcp { tool, input, .. } | Call::Other { tool, input } => {
            other::draw(&Other::typed(tool, input), drawing.server.as_ref(), input, answer, toggle, window, cx)
        }
        Call::WriteInput(_)
        | Call::FindInPage(_)
        | Call::Skill(_)
        | Call::Lsp(_)
        | Call::Sleep(_)
        | Call::Monitor(_)
        | Call::Schedule(_)
        | Call::Workflow(_)
        | Call::Unknown => super::typed::draw(call, answer, toggle, window, cx),
        Call::Questions | Call::Plan | Call::Todos(_) => super::super::empty(),
    }
}

fn ran(
    cmd: &Command,
    answer: Option<&Answer>,
    drawing: &BlockAround,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let background = drawing.background.is_some() || answer.is_some_and(Answer::in_the_background);
    match presentation(cmd, background, drawing.chunked) {
        Presentation::Command => command::draw(cmd, answer, toggle, window, cx),
        Presentation::Read(path) => files::read(path, None, answer, toggle, window, cx),
        Presentation::Search { pattern, path } => {
            search::draw(Looks::InFiles, pattern, path, answer, toggle, window, cx)
        }
    }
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
        let frame = output::standalone(&output, toggle, window, cx);
        let shown = output::draw(&output, frame, toggle, color, window, cx)
            .when(!images.is_empty(), |d| d.child(block::images(images, window, cx)));
        Some(shown.into_any_element())
    };
    line::drawn(line, Some(answer), opened, toggle, window, cx)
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
