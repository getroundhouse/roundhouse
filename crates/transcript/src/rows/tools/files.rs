use std::rc::Rc;

use client_core::calls::{EditFile, ReadFile, WriteFile, count, files};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, AppContext as _, Context, IntoElement, ParentElement, Render, Window};
use look::language;

use super::line::{CallLine, Preview, call_line};
use super::preview::EditPreview;
use super::{Answer, Toggle, amount, block, line, marks, numbered};
use crate::calls::diff;
use crate::calls::lines::{Counts, Mark, NumberedLine, Section};
use crate::find::Part as Text;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;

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
    let replaced = answer.and_then(Answer::hunks).map(diff::change_counts);
    let line = write_line(toggle, file.path, file.content.lines().count(), replaced);
    let opened = || Some(shown_file(toggle, file.path, &marks::marked(&Rc::new(written(file, answer))), window, cx));
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn shown_write(file: &WriteFile, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    shown_lines(file.path, &written(file, answer), answer, key, gather);
}

pub(super) fn written(file: &WriteFile, answer: Option<&Answer>) -> Vec<Section> {
    answer.and_then(Answer::hunks).map_or_else(|| vec![whole(file.content)], diff::from_hunks)
}

/// One over a file that was there is a change, counted like an edit, with what it `replaced`.
pub(super) fn write_line(toggle: &Toggle, path: &str, lines: usize, replaced: Option<Counts>) -> CallLine {
    let icon = if replaced.is_some() { IconName::FilePen } else { IconName::FilePlus };
    call_line(toggle.line_id(), icon, format!("Write {}", count(lines, "line", "lines")))
        .chip(changed(toggle, path, replaced))
        .copies(path.to_string())
}

pub(super) fn edit(file: &EditFile, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let sections = Rc::new(edited(file, answer));
    let line = edit_line(toggle, "Edit", file.path, file.path, &sections);
    let opened = || Some(shown_file(toggle, file.path, &marks::marked(&sections), window, cx));
    line::drawn(line, answer, opened, toggle, window, cx)
}

/// `named` is where it went if it moved. A change with no lines, as a file only moved has, has no counts or diff.
pub(super) fn edit_line(
    toggle: &Toggle,
    title: &'static str,
    path: &str,
    named: &str,
    sections: &Rc<Vec<Section>>,
) -> CallLine {
    let line = call_line(toggle.line_id(), IconName::FilePen, title).copies(named.to_string());
    if sections.iter().all(Vec::is_empty) {
        return line.chip(chip(toggle, named));
    }
    line.chip(changed(toggle, named, Some(diff::counts(sections)))).preview(preview(language(path), sections.clone()))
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
        .child(block::found_label(toggle, Text::Label, path, window, cx))
        .child(numbered::lines(toggle, Text::File, language(path), sections, window, cx))
        .into_any_element()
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

pub(super) fn chip(toggle: &Toggle, path: &str) -> look::Chip {
    path_chip(toggle, look::ChipKind::File, path, None)
}

/// Only a client with a file tab supplies a way to open the current file. The row shows the recorded result.
pub(super) fn path_chip(toggle: &Toggle, kind: look::ChipKind, path: &str, first: Option<u32>) -> look::Chip {
    let chip = look::chip(kind, look::ChipSize::Regular, path.to_string());
    match &toggle.shared.selection.file_links {
        Some(links) => chip.on_click(toggle.key.element("call-file"), links.open_from_call(path, first)),
        None => chip,
    }
}

fn changed(toggle: &Toggle, path: &str, counts: Option<Counts>) -> look::Chip {
    let file = chip(toggle, path);
    match counts {
        Some(Counts { added, removed }) => file.changed(added, removed),
        None => file,
    }
}

pub(super) fn whole(content: &str) -> Section {
    (1..).zip(content.lines()).map(|(number, text)| NumberedLine::new(Mark::Added, Some(number), text)).collect()
}

fn preview(language: &str, sections: Rc<Vec<Section>>) -> Preview {
    let preview = EditPreview::of(language, sections);
    Rc::new(move |_, cx: &mut App| {
        let preview = preview.clone();
        cx.new(|_| Shown(preview)).into()
    })
}

/// The preview as the line shows it while the pointer rests on it, which takes a view.
struct Shown(EditPreview);

impl Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}
