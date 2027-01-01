use std::borrow::Cow;
use std::rc::Rc;

use ::transcript::calls::files::{Read, edited, written};
use ::transcript::calls::lines::{Counts, Mark, Section};
use ::transcript::calls::{count, diff};
use client_ui::FilePlace;
use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Div, ElementId, IntoElement, ParentElement, Styled as _, Window, div};
use look::{Space, Typeset as _, language};
use protocol::capability::calls::call::{Edit, LineRange, Write};

use super::line::{CallLine, call_line};
use super::preview::EditPreview;
use super::{Answer, Toggle, amount, block, line, marks, numbered};
use crate::find::Part as Text;
use crate::{FileLink, FileLinks, FileTarget};

pub(super) fn read(
    path: &str,
    lines: Option<&LineRange>,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let read = Read::of(answer);
    let title = amount(read.lines.len(), read.images.len()).map_or_else(|| "Read".to_string(), |n| format!("Read {n}"));
    // The lines it asked for, where it named them, as an editor writes a place in a file.
    let named =
        lines.map(|lines| (lines.first, lines.count.map(|count| lines.first.saturating_add(count.saturating_sub(1)))));
    let file_chip = path_chip(toggle, look::ChipKind::File, path, named.map(|(first, _)| first));
    let file_chip = match named {
        Some((first, last)) => file_chip.lines(first, last),
        None => file_chip,
    };
    let can_open = read.has_label() || read.text.is_some();
    let line =
        call_line(toggle.line_id(), IconName::FileText, title).chip(file_chip).copies(path.to_string()).opens(can_open);
    let output = |text| block::output(toggle, Text::Output, text, look::colors(cx).text_muted, window, cx);
    let opened = || {
        if read.has_label() {
            // Its lines, or what else came back, then any images, such as a notebook's.
            let shown = block::frame(cx)
                .child(block::found_label(toggle, Text::Label, path, window, cx))
                .when(!read.lines.is_empty(), |d| {
                    d.child(numbered::lines(toggle, Text::File, language(path), &[read.section()], window, cx))
                })
                .when_some(read.text, |d, text| d.child(output(text)))
                .when(!read.images.is_empty(), |d| d.child(block::images(read.images, window, cx)));
            Some(shown.into_any_element())
        } else {
            read.text.map(|text| block::frame(cx).child(output(text)).into_any_element())
        }
    };
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn write(file: &Write, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let sections = Rc::new(written(file, answer.and_then(Answer::hunks)));
    let replaced = answer.and_then(Answer::hunks).map(diff::change_counts);
    let change = Change::new(&file.path, &sections, answer);
    let line = change.write_line(toggle, file.content.lines().count(), replaced);
    let opened = || Some(shown_file(toggle, &file.path, &marks::marked(&sections), window, cx));
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn edit(file: &Edit, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let sections = Rc::new(edited(file, answer.and_then(Answer::hunks)));
    let line = Change::new(&file.path, &sections, answer).edit_line(toggle, "Edit");
    let opened = || Some(shown_file(toggle, &file.path, &marks::marked(&sections), window, cx));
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
            let shown = preview_path(self.path, toggle.shared.worktree.as_deref());
            line.edit_chip(chip, EditPreview::of(&shown, self.sections.clone()))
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
            chip = opens(chip, id, link, links);
        }
        chip
    }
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

pub(super) fn path_chip(toggle: &Toggle, kind: look::ChipKind, path: &str, first: Option<u32>) -> look::Chip {
    let chip = look::chip(kind, look::ChipSize::Regular, path.to_string());
    match &toggle.shared.selection.file_links {
        Some(links) => opens(chip, toggle.key.element("call-file"), FileLink::from_worker(path, first), links),
        None => chip,
    }
}

fn opens(chip: look::Chip, id: ElementId, link: FileLink, links: &FileLinks) -> look::Chip {
    let place = if link.target == FileTarget::File { FilePlace::Chip } else { FilePlace::Changed };
    let menu = links.menu_of(link.clone(), place);
    chip.on_click(id, links.open_from_call(link)).when_some(menu, look::Chip::right_click_menu)
}

fn preview_path<'a>(path: &'a str, worktree: Option<&str>) -> Cow<'a, str> {
    FileLink::from_worker(path, None)
        .in_worktree(worktree, None)
        .filter(|relative| !relative.is_empty())
        .map_or(Cow::Borrowed(path), Cow::Owned)
}

#[cfg(test)]
mod tests {
    use super::preview_path;

    #[test]
    fn edit_preview_strips_the_worktree_prefix_and_keeps_outside_paths() {
        let root = Some("/Users/dev/roundhouse/workspaces/homelab/nakano");
        assert_eq!(
            preview_path("/Users/dev/roundhouse/workspaces/homelab/nakano/k8s/apps/values.yaml", root),
            "k8s/apps/values.yaml"
        );
        assert_eq!(preview_path("/Users/dev/.config/settings.toml", root), "/Users/dev/.config/settings.toml");
        assert_eq!(preview_path("src/client.rs", root), "src/client.rs");
        assert_eq!(
            preview_path("/Users/dev/roundhouse/workspaces/homelab/nakano", root),
            "/Users/dev/roundhouse/workspaces/homelab/nakano"
        );
        assert_eq!(preview_path("/workspaces/aspen/src/signal.rs", None), "/workspaces/aspen/src/signal.rs");
    }
}
