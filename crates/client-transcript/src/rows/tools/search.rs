use ::transcript::calls::files::file_name;
use ::transcript::calls::lines::rows_text;
use ::transcript::calls::{Found, Looks, listed, numbered as lines};
use client_ui::FilePlace;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Role, StatefulInteractiveElement as _,
    Styled, TestSupportExt as _, Window, div,
};
use look::{Hand as _, RightClickMenu as _, Typeset as _, language};

use super::line::call_line;
use super::{Answer, Toggle, block, line, numbered};
use crate::find::Part as Text;

/// The call doesn't say whether that's a folder or a file, and it's a folder more often, so it's taken for a file only
/// where its name has an extension.
fn looked_in(path: &str) -> look::ChipKind {
    if file_name(path).contains('.') { look::ChipKind::File } else { look::ChipKind::Folder }
}

pub(super) fn draw(
    looks: Looks,
    pattern: &str,
    path: Option<&str>,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let found = answer.and_then(Answer::found);
    let can_open = found.as_ref().is_some_and(|found| match found {
        Found::Lines(_) => true,
        Found::Files(_) | Found::Raw(_) => listed(found).is_some(),
        Found::Count { .. } | Found::Nothing => false,
    });
    let line = call_line(toggle.line_id(), IconName::Search, looks.title())
        .copies(pattern.to_string())
        .marked_pill(pattern.to_string(), toggle.marks(Text::Pill, pattern))
        .when_some(path, |line, path| line.chip(super::files::path_chip(toggle, looked_in(path), path, None)))
        .when_some(found.as_ref(), |line, found| line.note(found.summary()))
        .opens(can_open);
    let opened = || found.and_then(|found| opened(&found, toggle, window, cx));
    line::drawn(line, answer, opened, toggle, window, cx)
}

fn opened(found: &Found, toggle: &Toggle, window: &Window, cx: &App) -> Option<AnyElement> {
    let id = toggle.key.element(&Text::Found.name());
    let shown = match found {
        Found::Lines(files) => {
            let area = block::scroll_id(&id);
            let mut rows = Vec::new();
            for (i, file) in files.iter().enumerate() {
                let part = Text::nth(Text::FoundPath, i);
                let label = block::found_label(toggle, part, file.path, window, cx);
                let heading = if let Some(links) = &toggle.shared.selection.file_links {
                    let file = crate::FileLink::from_worker(file.path, file.lines.first().map(|(n, _)| *n));
                    let (menu, open) = (links.menu_of(file.clone(), FilePlace::Chip), links.open_from_call(file));
                    let label = label
                        .id(toggle.key.element(&part.name()))
                        .role(Role::Link)
                        .hand()
                        .on_click(move |_, _, cx| open(cx))
                        .test_support();
                    match menu {
                        Some(menu) => label.right_click_menu(menu, window).into_any_element(),
                        None => label.into_any_element(),
                    }
                } else {
                    label.into_any_element()
                };
                rows.push(heading);
                let lines = lines(file);
                let marks = toggle
                    .find
                    .marks_of(&(toggle.key.clone(), Text::nth(Text::FoundLines, i)), || rows_text(&lines).into());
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
