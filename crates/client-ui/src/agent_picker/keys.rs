use gpui_kit::{App, FocusHandle, KeyDownEvent, ScrollHandle, Window};

/// The row number still counts disabled rows, so the scroll handle can bring the right one into view.
pub(super) struct Column {
    pub(super) rows: Vec<(usize, FocusHandle)>,
    pub(super) chosen: Option<usize>,
    pub(super) scroll: ScrollHandle,
}

impl Column {
    pub(super) fn focused(&self, window: &Window) -> Option<usize> {
        self.rows.iter().position(|(_, handle)| handle.is_focused(window))
    }

    fn selected(&self) -> Option<usize> {
        self.rows.iter().position(|(index, _)| Some(*index) == self.chosen)
    }

    fn focus(&self, row: usize, window: &mut Window, cx: &mut App) {
        if let Some((index, handle)) = self.rows.get(row) {
            self.scroll.scroll_to_item(*index);
            handle.focus(window, cx);
        }
    }
}

/// Move across to what the chat runs now. Moving focus alone never changes an agent or a setting.
pub(super) fn navigate(columns: &[Column; 3], event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    if event.keystroke.modifiers.modified() {
        return;
    }
    let here = columns.iter().position(|column| column.focused(window).is_some()).unwrap_or(0);
    let (at, row) = match event.keystroke.key.as_str() {
        "left" => (here.saturating_sub(1), None),
        "right" => ((here + 1).min(columns.len() - 1), None),
        "up" => (here, columns[here].focused(window).map(|row| row.saturating_sub(1))),
        "down" => (here, columns[here].focused(window).map(|row| row + 1)),
        _ => return,
    };
    let target = &columns[at];
    target.focus(row.or_else(|| target.selected()).unwrap_or(0), window, cx);
    cx.stop_propagation();
}
