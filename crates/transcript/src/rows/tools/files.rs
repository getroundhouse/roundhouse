use std::rc::Rc;

use client_core::calls::{EditFile, ReadFile, WriteFile, count, files};
use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Div, ElementId, IntoElement, ParentElement, Styled as _, Window, div};
use look::{Space, Typeset as _, language};

use super::line::{CallLine, call_line};
use super::preview::EditPreview;
use super::{Answer, Toggle, amount, block, line, marks, numbered};
use crate::calls::diff;
use crate::calls::lines::{Counts, Mark, NumberedLine, Section};
use crate::find::Part as Text;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;
use crate::{FileLink, FileTarget};

pub(super) fn read(file: &ReadFile, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let read = Read::of(answer);
    let title = amount(read.lines.len(), read.images.len()).map_or_else(|| "Read".to_string(), |n| format!("Read {n}"));
    // The lines it asked for, where it named them, as an editor writes a place in a file.
    let named = file
        .lines
        .map(|lines| (lines.first, lines.count.map(|count| lines.first.saturating_add(count.saturating_sub(1)))));
    let file_chip = path_chip(toggle, look::ChipKind::File, file.path, named.map(|(first, _)| first));
    let file_chip = match named {
        Some((first, last)) => file_chip.lines(first, last),
        None => file_chip,
    };
    let can_open = !read.lines.is_empty() || !read.images.is_empty() || read.text.is_some();
    let line = call_line(toggle.line_id(), IconName::FileText, title)
        .chip(file_chip)
        .copies(file.path.to_string())
        .opens(can_open);
    let output = |text| block::output(toggle, Text::Output, text, look::colors(cx).text_muted, window, cx);
    let opened = || {
        if read.lines.is_empty() && read.images.is_empty() {
            read.text.map(|text| block::frame(cx).child(output(text)).into_any_element())
        } else {
            // Its lines, or what else came back, then any images, such as a notebook's.
            let shown = block::frame(cx)
                .child(block::found_label(toggle, Text::Label, file.path, window, cx))
                .when(!read.lines.is_empty(), |d| {
                    d.child(numbered::lines(toggle, Text::File, language(file.path), &[read.section()], window, cx))
                })
                .when_some(read.text, |d, text| d.child(output(text)))
                .when(!read.images.is_empty(), |d| d.child(block::images(read.images, window, cx)));
            Some(shown.into_any_element())
        }
    };
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn shown_read(file: &ReadFile, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    let read = Read::of(answer);
    line::shown_failure(answer, false, key, gather);
    gather.inside(key, Fold::Output, |gather| {
        if !read.lines.is_empty() || !read.images.is_empty() {
            gather.plain(key, Text::Label, file.path);
        }
        if !read.lines.is_empty() {
            gather.plain(key, Text::File, &numbered::shown_text(&[read.section()]));
        }
        if let Some(text) = read.text {
            gather.plain(key, Text::Output, &block::output_text(text));
        }
    });
}

struct Read<'a> {
    lines: Vec<(u32, &'a str)>,
    images: &'a [crate::attachments::Carried],
    /// A read with nothing to show opens to nothing, as one of an image recorded before the hub kept a tool's images
    /// does. A failure is shown under the line.
    text: Option<&'a str>,
}

impl<'a> Read<'a> {
    fn of(answer: Option<&'a Answer>) -> Self {
        let success = answer.and_then(Answer::success);
        // What has no numbers, such as what a command that only reads printed, shows as it came.
        let lines =
            answer.filter(|answer| answer.success().is_some()).map_or_default(|answer| files::lines(answer.output()));
        let images = answer.map_or_default(Answer::images);
        let text = success.filter(|text| lines.is_empty() && !text.trim().is_empty());
        Self { lines, images, text }
    }

    fn section(&self) -> Section {
        self.lines.iter().map(|(number, text)| NumberedLine::same(*number, text)).collect()
    }
}

pub(super) fn write(
    file: &WriteFile,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let sections = Rc::new(written(file, answer));
    let replaced = answer.and_then(Answer::hunks).map(diff::change_counts);
    let change = Change::new(file.path, &sections, answer);
    let line = change.write_line(toggle, file.content.lines().count(), replaced);
    let opened = || Some(shown_file(toggle, file.path, &marks::marked(&sections), window, cx));
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn shown_write(file: &WriteFile, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    shown_lines(file.path, &written(file, answer), answer, key, gather);
}

pub(super) fn written(file: &WriteFile, answer: Option<&Answer>) -> Vec<Section> {
    answer.and_then(Answer::hunks).map_or_else(|| vec![whole(file.content)], diff::from_hunks)
}

pub(super) fn edit(file: &EditFile, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let sections = Rc::new(edited(file, answer));
    let line = Change::new(file.path, &sections, answer).edit_line(toggle, "Edit");
    let opened = || Some(shown_file(toggle, file.path, &marks::marked(&sections), window, cx));
    line::drawn(line, answer, opened, toggle, window, cx)
}

/// Only a successful call leads to the workspace change. The lines in the chat always belong to this call.
pub(super) struct Change<'a> {
    path: &'a str,
    sections: &'a Rc<Vec<Section>>,
    pub(super) target: FileTarget,
}

impl<'a> Change<'a> {
    pub(super) fn new(path: &'a str, sections: &'a Rc<Vec<Section>>, answer: Option<&Answer>) -> Self {
        let target = if answer.and_then(Answer::success).is_some() { FileTarget::Change } else { FileTarget::File };
        Self { path, sections, target }
    }

    pub(super) fn write_line(&self, toggle: &Toggle, lines: usize, replaced: Option<Counts>) -> CallLine {
        let icon = if replaced.is_some() { IconName::FilePen } else { IconName::FilePlus };
        let line = call_line(toggle.line_id(), icon, format!("Write {}", count(lines, "line", "lines")));
        self.line(toggle, line, replaced)
    }

    pub(super) fn edit_line(&self, toggle: &Toggle, title: &'static str) -> CallLine {
        let line = call_line(toggle.line_id(), IconName::FilePen, title);
        self.line(toggle, line, self.counts())
    }

    pub(super) fn counts(&self) -> Option<Counts> {
        self.sections.iter().any(|s| !s.is_empty()).then(|| diff::counts(self.sections))
    }

    pub(super) fn line(&self, toggle: &Toggle, line: CallLine, counts: Option<Counts>) -> CallLine {
        let chip = self.chip(toggle, toggle.key.element("call-file"), counts);
        let line = line.copies(self.path.to_string());
        if self.target == FileTarget::Change && self.sections.iter().any(|s| !s.is_empty()) {
            line.edit_chip(chip, EditPreview::of(self.path, self.sections.clone()))
        } else {
            line.chip(chip)
        }
    }

    pub(super) fn chip(&self, toggle: &Toggle, id: ElementId, counts: Option<Counts>) -> look::Chip {
        let mut chip = look::chip(look::ChipKind::File, look::ChipSize::Regular, self.path.to_string());
        if let Some(Counts { added, removed }) = counts {
            chip = chip.changed(added, removed);
        }
        if let Some(links) = &toggle.shared.selection.file_links {
            let changed = self.sections.iter().flatten().skip_while(|l| l.mark == Mark::Same);
            let first = changed
                .clone()
                .find(|l| l.mark != Mark::Removed)
                .or_else(|| changed.into_iter().next())
                .and_then(|l| l.number);
            let mut link = FileLink::from_worker(self.path, first.filter(|_| self.target == FileTarget::Change));
            link.target = self.target;
            chip = chip.on_click(id, links.open_from_call(link));
        }
        chip
    }
}

pub(super) fn shown_edit(file: &EditFile, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    shown_lines(file.path, &edited(file, answer), answer, key, gather);
}

/// What `file`'s edit changes, from the patch the agent sent back, or worked out from the call before it has.
pub(super) fn edited(file: &EditFile, answer: Option<&Answer>) -> Vec<Section> {
    answer
        .and_then(Answer::hunks)
        .map_or_else(|| file.edits.iter().map(|(old, new)| diff::from_text(old, new)).collect(), diff::from_hunks)
}

pub(super) fn shown_file(toggle: &Toggle, path: &str, sections: &[Section], window: &Window, cx: &App) -> AnyElement {
    block::frame(cx)
        .child(heading(
            toggle.key.element("copy-added"),
            label(toggle, Text::Label, path, window, cx),
            sections,
            window,
            cx,
        ))
        .child(numbered::lines(toggle, Text::File, language(path), sections, window, cx))
        .into_any_element()
}

pub(super) fn label(toggle: &Toggle, part: Text, path: &str, window: &Window, cx: &App) -> Div {
    div()
        .min_w_0()
        .truncate()
        .typeset_code(window, cx)
        .text_color(look::colors(cx).text_muted)
        .child(crate::find::marked(path.to_string().into(), &toggle.marks(part, path), &[], None))
}

pub(super) fn heading(
    id: impl Into<ElementId>,
    label: impl IntoElement,
    sections: &[Section],
    window: &Window,
    cx: &App,
) -> Div {
    let added =
        sections.iter().flatten().filter(|l| l.mark == Mark::Added).map(|l| l.text.as_str()).collect::<Vec<_>>();
    let copy = (!added.is_empty()).then(|| look::copy_button(id, added.join("\n"), "Copy added lines", window, cx));
    h_flex().px(Space::Medium).py(Space::Small).gap(Space::Small).child(label).child(div().flex_1()).children(copy)
}

pub(super) fn shown_lines(
    path: &str,
    sections: &[Section],
    answer: Option<&Answer>,
    key: &ItemKey,
    gather: &mut Gather,
) {
    line::shown_failure(answer, false, key, gather);
    gather.inside(key, Fold::Output, |gather| {
        gather.plain(key, Text::Label, path);
        gather.plain(key, Text::File, &numbered::shown_text(sections));
    });
}

/// Only a client with a file tab supplies a way to open the current file. The row shows the recorded result.
pub(super) fn path_chip(toggle: &Toggle, kind: look::ChipKind, path: &str, first: Option<u32>) -> look::Chip {
    let chip = look::chip(kind, look::ChipSize::Regular, path.to_string());
    match &toggle.shared.selection.file_links {
        Some(links) => {
            chip.on_click(toggle.key.element("call-file"), links.open_from_call(FileLink::from_worker(path, first)))
        }
        None => chip,
    }
}

pub(super) fn whole(content: &str) -> Section {
    (1..).zip(content.lines()).map(|(number, text)| NumberedLine::new(Mark::Added, Some(number), text)).collect()
}
