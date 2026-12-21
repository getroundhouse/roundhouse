//! Opened, what the cell holds afterwards, all of it added, since the call doesn't say what it held before.

use std::rc::Rc;

use ::transcript::calls::files::source;
use ::transcript::calls::typed;
use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, Window};
use protocol::capability::calls::call::NotebookEdit;

use super::files::{Change, shown_file};
use super::line::call_line;
use super::{Answer, Toggle, line, marks};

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
