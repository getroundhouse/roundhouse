//! A patch of one file says what it did to it, as an edit or a write does, and a patch of several says how many it
//! changed.

use std::rc::Rc;

use ::transcript::calls::files::file_name;
use ::transcript::calls::lines::{Counts, Section};
use ::transcript::calls::patch::{Does, Patched, patched};
use ::transcript::calls::{count, diff};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};
use look::language;
use protocol::capability::calls::call::Patch;

use super::files::{self, Change};
use super::line::{CallLine, call_line};
use super::{Answer, Toggle, block, line, marks, numbered};
use crate::FileTarget;
use crate::find::Part as Text;

pub(super) fn draw(patch: &Patch, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let files = patched(patch, answer.map(Answer::output));
    let line = if let [file] = files.as_slice() {
        line(file, toggle, answer)
    } else {
        let Counts { added, removed } = files.iter().map(|file| diff::counts(&file.sections)).sum();
        call_line(toggle.line_id(), IconName::Files, format!("Edit {}", count(files.len(), "file", "files")))
            .counts(added, removed)
            .note(names(&files))
            .copies(files.iter().map(|file| file.path).collect::<Vec<_>>().join("\n"))
    }
    .opens(!files.is_empty());
    let opened = || {
        let parts = files.iter().enumerate().flat_map(|(i, file)| {
            let part = Text::nth(Text::FoundPath, i);
            let label = if files.len() > 1 {
                let change = change(file, answer);
                let name = file.label();
                let marks = toggle.marks(part, &name);
                change
                    .chip(toggle, toggle.key.element(&part.name()), change.counts())
                    .label(name.clone())
                    .when(!marks.is_empty(), |chip| {
                        chip.marked_label(crate::find::marked(name.into(), &marks, &[], None))
                    })
                    .gone(file.does == Does::Deletes)
                    .gives_way()
                    .into_any_element()
            } else {
                files::label(toggle, part, &file.label(), window, cx).into_any_element()
            };
            let copy = (toggle.key.element(&part.name()), "copy-added");
            let label = files::heading(copy, label, &file.sections, window, cx).into_any_element();
            let separator = (i > 0).then(|| block::separator().into_any_element());
            let lines = (!file.sections.is_empty()).then(|| {
                let sections = marks::marked(&file.sections);
                numbered::lines(toggle, Text::nth(Text::FoundLines, i), language(file.path), &sections, window, cx)
            });
            let deleted = (file.does == Does::Deletes).then(|| block::label("Deleted", window, cx).into_any_element());
            [separator, Some(label), lines, deleted].into_iter().flatten()
        });
        (!files.is_empty()).then(|| block::frame(cx).children(parts).into_any_element())
    };
    line::drawn(line, answer, opened, toggle, window, cx)
}

fn change<'a>(file: &'a Patched, answer: Option<&Answer>) -> Change<'a> {
    let mut change = Change::new(file.path, &file.sections, answer);
    if change.target == FileTarget::Change {
        if file.does == Does::Deletes {
            change.target = FileTarget::Deletion;
        } else if let Some(to) = file.moved_to {
            return Change::new(to, &file.sections, answer);
        }
    }
    change
}

fn line(file: &Patched, toggle: &Toggle, answer: Option<&Answer>) -> CallLine {
    let change = change(file, answer);
    match file.does {
        Does::Adds { lines, replaced } => {
            change.write_line(toggle, lines, replaced.then(|| diff::counts(&file.sections)))
        }
        Does::Deletes => call_line(toggle.line_id(), IconName::Trash, "Delete")
            .copies(file.path.to_string())
            .chip(change.chip(toggle, toggle.key.element("call-file"), None).gone(true)),
        Does::Changes => {
            let title = if file.moved_to.is_some() { "Move" } else { "Edit" };
            change.edit_line(toggle, title)
        }
    }
}

/// Each file a patch changes, with its label, path and diff, for where it's asked about before it's made. A file it
/// deletes has an empty diff.
pub(super) fn asked(patch: &Patch) -> Vec<(String, &str, Rc<Vec<Section>>)> {
    patched(patch, None).into_iter().map(|file| (file.label(), file.path, file.sections)).collect()
}

fn names(files: &[Patched]) -> String {
    files.iter().map(|file| file_name(file.moved_to.unwrap_or(file.path))).collect::<Vec<_>>().join(", ")
}
