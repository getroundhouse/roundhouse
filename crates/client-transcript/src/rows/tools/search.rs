use client_core::calls::files::file_name;
use client_core::calls::{FileLines, Found, Search};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Role, StatefulInteractiveElement as _,
    Styled, TestSupportExt as _, Window, div,
};
use look::{Hand as _, Typeset as _, language};

use super::line::call_line;
use super::{Answer, Toggle, block, line, numbered};
use crate::calls::lines::NumberedLine;
use crate::find::Part as Text;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;

/// The call doesn't say whether that's a folder or a file, and it's a folder more often, so it's taken for a file only
/// where its name has an extension.
fn looked_in(path: &str) -> look::ChipKind {
    if file_name(path).contains('.') { look::ChipKind::File } else { look::ChipKind::Folder }
}

/// More files than are worth listing in a block.
const LISTED_FILES: usize = 200;

pub(super) fn draw(search: &Search, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let found = found(answer);
    let can_open = found.as_ref().is_some_and(|found| match found {
        Found::Lines(_) => true,
        Found::Files(_) | Found::Raw(_) => listed(found).is_some(),
        Found::Count { .. } | Found::Nothing => false,
    });
    let line = call_line(toggle.line_id(), IconName::Search, search.title())
        .copies(search.pattern.to_string())
        .marked_pill(search.pattern.to_string(), toggle.marks(Text::Pill, search.pattern))
        .when_some(search.path, |line, path| line.chip(super::files::path_chip(toggle, looked_in(path), path, None)))
        .when_some(found.as_ref(), |line, found| line.note(found.summary()))
        .opens(can_open);
    let opened = || found.and_then(|found| opened(&found, toggle, window, cx));
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn shown(search: &Search, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    gather.plain(key, Text::Pill, search.pattern);
    line::shown_failure(answer, false, key, gather);
    let Some(found) = found(answer) else { return };
    gather.inside(key, Fold::Output, |gather| match &found {
        Found::Lines(files) => {
            for (i, file) in files.iter().enumerate() {
                gather.plain(key, Text::nth(Text::FoundPath, i), file.path);
                gather.plain(key, Text::nth(Text::FoundLines, i), &numbered::rows_text(&lines(file)));
            }
        }
        Found::Files(_) | Found::Raw(_) => {
            if let Some(text) = listed(&found) {
                gather.plain(key, Text::Found, &block::output_text(&text));
            }
        }
        Found::Count { .. } | Found::Nothing => {}
    });
}

fn found(answer: Option<&Answer>) -> Option<Found<'_>> {
    let answer = answer?;
    Some(Found::of(answer.success()?, answer.output()))
}

fn opened(found: &Found, toggle: &Toggle, window: &Window, cx: &App) -> Option<AnyElement> {
    let id = Text::Found.element(toggle.key);
    let shown = match found {
        Found::Lines(files) => {
            let area = block::scroll_id(&id);
            let mut rows = Vec::new();
            for (i, file) in files.iter().enumerate() {
                let part = Text::nth(Text::FoundPath, i);
                let label = block::found_label(toggle, part, file.path, window, cx);
                let heading = if let Some(links) = &toggle.shared.selection.file_links {
                    let file = crate::FileLink::from_worker(file.path, file.lines.first().map(|(n, _)| *n));
                    let open = links.open_from_call(file);
                    label
                        .id(part.element(toggle.key))
                        .role(Role::Link)
                        .hand()
                        .on_click(move |_, _, cx| open(cx))
                        .test_support()
                        .into_any_element()
                } else {
                    label.into_any_element()
                };
                rows.push(heading);
                let lines = lines(file);
                let marks = toggle.find.marks_of(&(toggle.key.clone(), Text::nth(Text::FoundLines, i)), || {
                    numbered::rows_text(&lines).into()
                });
                rows.extend(numbered::rows(language(file.path), &lines, &marks, Some(&area), window, cx));
            }
            numbered::scrolling(toggle, &id, div().id(id.clone()).pb(look::Space::Small).children(rows), window)
                .into_any_element()
        }
        Found::Files(_) | Found::Raw(_) => {
            block::output(toggle, Text::Found, &listed(found)?, look::colors(cx).text, window, cx)
        }
        Found::Count { .. } | Found::Nothing => return None,
    };
    Some(block::frame(cx).typeset_code(window, cx).child(shown).into_any_element())
}

fn lines(file: &FileLines) -> Vec<NumberedLine> {
    file.lines.iter().map(|(number, text)| NumberedLine::same(*number, text)).collect()
}

fn listed(found: &Found) -> Option<String> {
    match found {
        Found::Files(files) => Some(files.iter().take(LISTED_FILES).copied().collect::<Vec<_>>().join("\n")),
        Found::Raw(text) => Some((*text).to_string()),
        Found::Lines(_) | Found::Count { .. } | Found::Nothing => None,
    }
}
