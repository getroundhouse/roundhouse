//! Opened, what the cell holds afterwards, all of it added, since the call doesn't say what it held before.

use std::rc::Rc;

use client_core::calls::typed;
use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, Window};
use protocol::capability::calls::call::{CellEdit, NotebookEdit};

use super::files::{Change, shown_file, shown_lines, whole};
use super::line::call_line;
use super::{Answer, Toggle, line, marks};
use crate::calls::lines::Section;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;

pub(super) fn draw(
    edit: &NotebookEdit,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let sections = Rc::new(source(edit));
    let line = call_line(toggle.line_id(), IconName::NotebookPen, typed::notebook_title(edit));
    let line = Change::new(&edit.path, &sections, answer).line(toggle, line, None);
    let opened =
        || (!sections.is_empty()).then(|| shown_file(toggle, &edit.path, &marks::marked(&sections), window, cx));
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn shown(edit: &NotebookEdit, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    let sections = source(edit);
    if sections.is_empty() {
        line::shown_failure(answer, false, key, gather);
    } else {
        shown_lines(&edit.path, &sections, answer, key, gather);
    }
}

fn source(edit: &NotebookEdit) -> Vec<Section> {
    match edit.does {
        CellEdit::Delete => Vec::new(),
        CellEdit::Replace | CellEdit::InsertAfter | CellEdit::Unknown if edit.source.is_empty() => Vec::new(),
        CellEdit::Replace | CellEdit::InsertAfter | CellEdit::Unknown => vec![whole(&edit.source)],
    }
}
