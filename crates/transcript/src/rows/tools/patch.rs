//! A patch of one file says what it did to it, as an edit or a write does, and a patch of several says how many it
//! changed.

use std::rc::Rc;

use client_core::calls::files::file_name;
use client_core::calls::{count, typed};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};
use look::language;
use protocol::capability::calls::call::{FilePatch, Patch, PatchChange};
use protocol::capability::calls::output::FileOutcome;
use protocol::event::FileChange;

use super::files::{self, Change, whole};
use super::line::{CallLine, call_line};
use super::{Answer, Toggle, block, line, marks, numbered};
use crate::FileTarget;
use crate::calls::diff;
use crate::calls::lines::{Counts, Section};
use crate::find::Part as Text;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;

pub(super) fn draw(patch: &Patch, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let files = patched(patch, answer);
    let line = if let [file] = files.as_slice() {
        file.line(toggle, answer)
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
                let change = file.change(answer);
                let name = file.label();
                let marks = toggle.marks(part, &name);
                change
                    .chip(toggle, part.element(toggle.key), change.counts())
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
            let copy = (part.element(toggle.key), "copy-added");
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

pub(super) fn shown(patch: &Patch, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    let files = patched(patch, answer);
    line::shown_failure(answer, false, key, gather);
    gather.inside(key, Fold::Output, |gather| {
        for (i, file) in files.iter().enumerate() {
            gather.plain(key, Text::nth(Text::FoundPath, i), &file.label());
            if !file.sections.is_empty() {
                gather.plain(key, Text::nth(Text::FoundLines, i), &numbered::shown_text(&file.sections));
            }
        }
    });
}

struct Patched<'a> {
    path: &'a str,
    moved_to: Option<&'a str>,
    does: Does,
    /// From what came back, with the file's own line numbers, or before then or where its agent didn't say, from the
    /// patch itself, without them.
    sections: Rc<Vec<Section>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
    /// Writes a file of this many lines, which `replaced` one that was there, when what came back says so.
    Adds {
        lines: usize,
        replaced: bool,
    },
    Deletes,
    /// Changes what's in it, or only moves it, or something this build doesn't know.
    Changes,
}

impl Patched<'_> {
    fn change(&self, answer: Option<&Answer>) -> Change<'_> {
        let mut change = Change::new(self.path, &self.sections, answer);
        if change.target == FileTarget::Change {
            if self.does == Does::Deletes {
                change.target = FileTarget::Deletion;
            } else if let Some(to) = self.moved_to {
                return Change::new(to, &self.sections, answer);
            }
        }
        change
    }

    fn line(&self, toggle: &Toggle, answer: Option<&Answer>) -> CallLine {
        let change = self.change(answer);
        match self.does {
            Does::Adds { lines, replaced } => {
                change.write_line(toggle, lines, replaced.then(|| diff::counts(&self.sections)))
            }
            Does::Deletes => call_line(toggle.line_id(), IconName::Trash, "Delete")
                .copies(self.path.to_string())
                .chip(change.chip(toggle, toggle.key.element("call-file"), None).gone(true)),
            Does::Changes => {
                let title = if self.moved_to.is_some() { "Move" } else { "Edit" };
                change.edit_line(toggle, title)
            }
        }
    }

    fn label(&self) -> String {
        self.moved_to.map_or_else(|| self.path.to_string(), |to| format!("{} → {to}", self.path))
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

fn patched<'a>(patch: &'a Patch, answer: Option<&'a Answer>) -> Vec<Patched<'a>> {
    let output = answer.map(Answer::output);
    patch.files.iter().map(|file| one(file, typed::outcome(file, output))).collect()
}

fn one<'a>(file: &'a FilePatch, outcome: Option<&FileOutcome>) -> Patched<'a> {
    let returned = outcome.and_then(|outcome| match &outcome.change {
        Some(FileChange::Changed { hunks }) => Some(diff::from_hunks(hunks)),
        Some(FileChange::Created | FileChange::Unknown) | None => None,
    });
    let (does, moved_to, sections) = match &file.change {
        PatchChange::Add { content } => {
            let does = Does::Adds { lines: content.lines().count(), replaced: returned.is_some() };
            (does, None, returned.unwrap_or_else(|| vec![whole(content)]))
        }
        PatchChange::Delete => (Does::Deletes, None, Vec::new()),
        PatchChange::Update { move_to, hunks } => {
            let from_patch = || hunks.iter().map(|hunk| diff::unnumbered(&hunk.lines)).collect();
            (Does::Changes, move_to.as_deref(), returned.unwrap_or_else(from_patch))
        }
        PatchChange::Unknown => (Does::Changes, None, returned.unwrap_or_default()),
    };
    Patched { path: &file.path, moved_to, does, sections: Rc::new(sections) }
}
