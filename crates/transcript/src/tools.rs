use std::borrow::Cow;
use std::rc::Rc;

use protocol::attachment::Attachment;
use protocol::capability::calls::Call;
use protocol::capability::calls::call::{Command, Fetch, NotebookEdit, Patch, StartSubagent};
use protocol::client::reader::{Command as RemoteCommand, Item};
use protocol::event::ContentBlock;
use protocol::short_text::nothing_hidden;
use serde_json::Value;

use crate::calls::command::{self, Presentation};
use crate::calls::files::{self, Read};
use crate::calls::lines::{Section, rows_text, shown_text};
use crate::calls::{self, Browser, CommandCall, Found, Other, Outcome, Prepared, agent, typed};
use crate::output::{Control, Output, output_text, shown};
use crate::reading::Emit;
use crate::{Fold, Part, chunked, remote_command, visible_call};

type Answer<'a> = calls::Answer<'a, &'a Attachment>;

const OPEN: &[Fold] = &[Fold::Output];

pub(super) fn visit(item: &Item, block: &ContentBlock, output: Option<&str>, structured: bool, emit: &mut Emit<'_>) {
    let answer = Answer::for_item(
        item,
        structured,
        |_, source| {
            Rc::new(match output {
                Some(text) => Prepared::excerpt(source, Cow::Borrowed(text)),
                None => Prepared::new(Cow::Borrowed(source)),
            })
        },
        std::convert::identity,
    );
    let answer = answer.as_ref();
    if let Some(tool) = visible_call(block) {
        if calls::shown_by_another_item(tool, item.reply.as_deref()) {
            return;
        }
        call(tool, item, answer, emit);
    } else if let Some(answer) = answer.filter(|_| matches!(block, ContentBlock::CallResult { .. })) {
        result(answer, emit);
    } else {
        return;
    }
    if let Some(Outcome::Denied(denied)) = answer.map(Answer::outcome)
        && let Some(said) = calls::said(denied)
    {
        emit(Part::Said, &[], said, false);
    }
}

fn call(tool: &Call, item: &Item, answer: Option<&Answer>, emit: &mut Emit<'_>) {
    let hunks = || answer.and_then(Answer::hunks);
    let output = || answer.map(Answer::output);
    match tool {
        Call::Command(command) => command_text(command, item, answer, emit),
        Call::Read(file) => read(&file.path, answer, emit),
        Call::ViewImage(view) => read(&view.path, answer, emit),
        Call::Write(file) => change(&file.path, &files::written(file, hunks()), answer, emit),
        Call::Edit(file) => change(&file.path, &files::edited(file, hunks()), answer, emit),
        Call::NotebookEdit(cell) => notebook(cell, answer, emit),
        Call::Patch(patch) => changes(patch, answer, emit),
        Call::Search(search) => search_text(&search.pattern, answer, emit),
        Call::FindFiles(find) => search_text(&find.pattern, answer, emit),
        Call::Subagent(start) => agent_text(start, item, answer, emit),
        Call::MessageSubagent(to) => {
            emit(Part::Asked, OPEN, &to.message, true);
            details(answer, emit);
        }
        Call::WaitForSubagents(_) | Call::StopSubagent(_) => details(answer, emit),
        Call::Fetch(fetch) => fetched(fetch, answer, emit),
        Call::WebSearch(search) => pages(&search.query, answer, emit),
        Call::Mcp { input, .. } if let Some(browser) = Browser::of(tool) => {
            emit(Part::Title, &[], &browser.line(output()), false);
            opened(input, answer, emit);
        }
        Call::Mcp { input, .. } if CommandCall::of(tool, answer).is_some() => {
            emit(Part::Input, OPEN, &calls::json(input), false);
        }
        Call::Advisor => {
            failure(answer, emit);
            if let Some(advice) = answer.and_then(Answer::advice) {
                emit(Part::Advice, OPEN, advice, true);
            }
        }
        Call::GenerateImage(made) => {
            failure(answer, emit);
            if let Some(asked) = typed::image_prompt(made, output()) {
                emit(Part::Ask, OPEN, asked, false);
            }
        }
        Call::Mcp { tool, input, .. } | Call::Other { tool, input } => {
            let other = Other::typed(tool, input);
            if other.tool.is_some() {
                emit(Part::Title, &[], &other.title, false);
            }
            opened(input, answer, emit);
        }
        Call::WriteInput(_)
        | Call::FindInPage(_)
        | Call::Skill(_)
        | Call::Lsp(_)
        | Call::Sleep(_)
        | Call::Monitor(_)
        | Call::Schedule(_)
        | Call::Workflow(_)
        | Call::Unknown => {
            emit(Part::Input, OPEN, &typed::input(tool), false);
            details(answer, emit);
        }
        Call::Questions | Call::Plan | Call::Todos(_) => {}
    }
}

pub(super) fn remote_command(command: &RemoteCommand, emit: &mut Emit<'_>) {
    emit(Part::Command, OPEN, &nothing_hidden(&command.command), false);
    if let Some(ended) = remote_command::finished(command).filter(|ended| !ended.output.trim().is_empty()) {
        emit(Part::Output, OPEN, &output_text(&ended.output), false);
    }
}

fn command_text(command: &Command, item: &Item, answer: Option<&Answer>, emit: &mut Emit<'_>) {
    let background = item.background.is_some() || answer.is_some_and(Answer::in_the_background);
    match command::presentation(command, background, chunked(item) || answer.is_some_and(Answer::is_excerpt)) {
        Presentation::Read(path) => return read(path, answer, emit),
        Presentation::Search { pattern, .. } => return search_text(pattern, answer, emit),
        Presentation::Command => {}
    }
    if let Some(title) = command.described() {
        emit(Part::Title, &[], title, false);
    }
    emit(Part::Command, OPEN, command.command.trim(), false);
    details(answer.filter(|answer| answer.came_back()), emit);
}

fn read(path: &str, answer: Option<&Answer>, emit: &mut Emit<'_>) {
    let read = Read::of(answer);
    failure(answer, emit);
    if read.has_label() {
        emit(Part::Label, OPEN, path, false);
    }
    if !read.lines.is_empty() {
        emit(Part::File, OPEN, &shown_text(&[read.section()]), false);
    }
    if let Some(text) = read.text {
        emit(Part::Output, OPEN, &output_text(text), false);
    }
}

fn notebook(cell: &NotebookEdit, answer: Option<&Answer>, emit: &mut Emit<'_>) {
    let sections = files::source(cell);
    if sections.is_empty() {
        failure(answer, emit);
    } else {
        change(&cell.path, &sections, answer, emit);
    }
}

fn change(path: &str, sections: &[Section], answer: Option<&Answer>, emit: &mut Emit<'_>) {
    failure(answer, emit);
    emit(Part::Label, OPEN, path, false);
    emit(Part::File, OPEN, &shown_text(sections), false);
}

fn changes(patch: &Patch, answer: Option<&Answer>, emit: &mut Emit<'_>) {
    failure(answer, emit);
    for (i, file) in calls::patch::patched(patch, answer.map(Answer::output)).iter().enumerate() {
        emit(Part::nth(Part::FoundPath, i), OPEN, &file.label(), false);
        if !file.sections.is_empty() {
            emit(Part::nth(Part::FoundLines, i), OPEN, &shown_text(&file.sections), false);
        }
    }
}

fn search_text(pattern: &str, answer: Option<&Answer>, emit: &mut Emit<'_>) {
    emit(Part::Pill, &[], pattern, false);
    failure(answer, emit);
    let Some(found) = answer.and_then(Answer::found) else { return };
    match &found {
        Found::Lines(files) => {
            for (i, file) in files.iter().enumerate() {
                emit(Part::nth(Part::FoundPath, i), OPEN, file.path, false);
                emit(Part::nth(Part::FoundLines, i), OPEN, &rows_text(&calls::numbered(file)), false);
            }
        }
        Found::Files(_) | Found::Raw(_) => {
            if let Some(text) = calls::listed(&found) {
                emit(Part::Found, OPEN, &output_text(&text), false);
            }
        }
        Found::Count { .. } | Found::Nothing => {}
    }
}

fn agent_text(start: &StartSubagent, item: &Item, answer: Option<&Answer>, emit: &mut Emit<'_>) {
    if let Some(title) = agent::description(start) {
        emit(Part::Title, &[], title, false);
    }
    failure(answer, emit);
    if let Some(prompt) = agent::prompt(start) {
        emit(Part::Asked, OPEN, prompt, true);
    }
    if let Some(report) = calls::agent::report(item.invocations.last(), answer) {
        emit(Part::Report, OPEN, report, true);
    }
}

fn fetched(fetch: &Fetch, answer: Option<&Answer>, emit: &mut Emit<'_>) {
    failure(answer, emit);
    emit(Part::Label, OPEN, &fetch.url, false);
    if let Some(prompt) = fetch.asking.as_deref() {
        emit(Part::Ask, OPEN, prompt, false);
    }
    if let Some(text) = answer.and_then(Answer::prose) {
        emit(Part::Answer, OPEN, text, true);
    }
}

fn pages(query: &str, answer: Option<&Answer>, emit: &mut Emit<'_>) {
    emit(Part::Pill, &[], query, false);
    failure(answer, emit);
    let Some(results) = answer.and_then(Answer::results) else { return };
    for (i, link) in results.links().iter().enumerate() {
        emit(Part::nth(Part::Link, i), OPEN, &link.title, false);
    }
    if !results.findings().is_empty() {
        emit(Part::Findings, OPEN, results.findings(), true);
    }
}

fn failure(answer: Option<&Answer>, emit: &mut Emit<'_>) {
    if let Some(failed) = answer.and_then(Answer::failure)
        && !failed.output.trim().is_empty()
    {
        emit(Part::Error, OPEN, &output_text(failed.output), false);
    }
}

fn details(answer: Option<&Answer>, emit: &mut Emit<'_>) {
    if let Some(answer) = answer
        && let Some(text) = answer.details()
    {
        emit(Part::Output, OPEN, &shown(Part::Output, text, answer.is_excerpt()), false);
    }
}

fn opened(input: &Value, answer: Option<&Answer>, emit: &mut Emit<'_>) {
    emit(Part::Input, OPEN, &calls::json(input), false);
    if let Some(answer) = answer.filter(|answer| answer.came_back()) {
        result(answer, emit);
    }
}

fn result(answer: &Answer, emit: &mut Emit<'_>) {
    let output = Output::of(answer);
    for piece in &output.body {
        emit(piece.part, OPEN, &shown(piece.part, piece.text, answer.is_excerpt()), false);
    }
    if let Control::Data(data) = output.control {
        emit(Part::Structured, &[Fold::Output, Fold::Structured], data, false);
    }
}
