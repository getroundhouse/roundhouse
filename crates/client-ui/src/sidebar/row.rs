use client_core::workspace_lines::Drawn;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, ElementId, ParentElement as _, Pixels, SharedString, Styled as _, Window, div};
use look::{LineText, Placed, Signal, Space, Typeset, Work};

use super::{ROW_PAD, ROW_SIZE};

const MARK_INDENT: Space = Space::Small;
pub const MARK_GAP: Space = Space::Small;

pub fn title_inset(window: &Window) -> Pixels {
    ROW_PAD.size() + MARK_INDENT.size() + look::Size::Row.width(window) + MARK_GAP.size()
}

pub struct WorkspaceRow {
    pub id: ElementId,
    pub name: SharedString,
    /// The project's name, where nothing around the row says it.
    pub project: Option<SharedString>,
    pub mark: (Signal, Work),
    pub needs_a_look: bool,
    pub selected: bool,
    /// Such as its lines changed.
    pub end: Option<AnyElement>,
}

impl WorkspaceRow {
    pub fn draw(self, text: &LineText, cx: &App) -> look::ListRow {
        let Self { id, name, project, mark: (signal, work), needs_a_look, selected, end } = self;
        let row = look::list_row(id, ROW_SIZE).indent(MARK_INDENT.size()).chosen(selected);
        let row = match project {
            Some(project) => row.button(format!("{name}, {project}")).tooltip(format!("Project · {project}")),
            None => row.button(name.clone()),
        };
        let title = text.body.set(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis());
        row.child(
            h_flex()
                .w_full()
                .gap(MARK_GAP)
                .when(needs_a_look, Typeset::emphasis)
                // Selecting a row only changes its background, since a name that brightened would read as news.
                .when(!needs_a_look, |d| d.text_color(look::colors(cx).text_muted))
                .child(look::mark(signal, work, look::Size::Row, cx))
                .child(h_flex().flex_1().min_w_0().child(title.child(name)).children(end)),
        )
    }
}

/// They're code, smaller than the name, so they're set on its baseline.
pub fn lines(id: impl Into<ElementId>, drawn: Drawn, code: &Placed) -> look::LinesChanged {
    look::lines_changed(look::LinesKind::Workspace, drawn.added, drawn.removed)
        .written_as(written_counts::shortened)
        .as_last_read(drawn.as_last_read)
        .said(id, drawn.said())
        .placed(code)
}
