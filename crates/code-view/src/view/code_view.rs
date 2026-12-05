use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::input::{Editor, EditorState};
use gpui_kit::component::input::Escape;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Task, Window, div,
};
use look::Typeset as _;

use crate::colouring::{Coloured, highlighter_of};
use crate::finding::Finder;
use crate::numbers::Numbers;
use crate::style::{TAB, editor_style, paddings};

/// Lines of code, numbered and in colour, that can be selected, copied and searched. It's read-only, since nothing
/// shown in it is saved yet.
pub struct CodeView {
    pub(crate) editor: Entity<EditorState>,
    /// What the editor's highlighter colours the text with.
    pub(crate) coloured: Rc<RefCell<Coloured>>,
    /// Working out what changed in the text shown last. Showing another drops it.
    pub(super) changing: Option<Task<()>>,
    /// Working out the colours of the text shown last, off the main thread. Showing another drops it.
    pub(super) colouring: Option<Task<()>>,
    pub(crate) finding: Option<Finder>,
    _editing: Subscription,
}

impl CodeView {
    /// Shows nothing until it's given lines.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let coloured = Rc::new(RefCell::new(Coloured::default()));
        let (highlighter, style) = (highlighter_of(&coloured), editor_style(cx));
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx);
            editor.set_readonly(true, cx);
            // Find is the app's own bar, so the editor leaves the key to it.
            editor.set_searchable(false, cx);
            editor.set_soft_wrap(false, window, cx);
            editor.set_folding(false, window, cx);
            editor.set_indent_guides(false, window, cx);
            editor.set_tab_size(TAB, cx);
            editor.set_editor_style(style);
            editor.set_editor_paddings(paddings());
            editor.set_highlighter_factory(highlighter, cx);
            editor
        });
        // The find bar says how many matches there are, which changes with the text.
        let editing = cx.observe(&editor, |_, _, cx| cx.notify());
        Self { editor, coloured, changing: None, colouring: None, finding: None, _editing: editing }
    }

    /// What it shows.
    pub fn text(&self, cx: &App) -> SharedString {
        self.editor.read(cx).value()
    }

    /// What's selected of what it shows.
    pub fn selected(&self, cx: &App) -> SharedString {
        self.editor.read(cx).selected_value()
    }

    /// Whether the lines or the find bar have the keyboard.
    pub fn has_the_keyboard(&self, window: &Window, cx: &App) -> bool {
        let in_the_bar = self.finding.as_ref().is_some_and(|finding| finding.field.focus_handle(cx).is_focused(window));
        in_the_bar || self.editor.focus_handle(cx).is_focused(window)
    }
}

impl Focusable for CodeView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.focus_handle(cx)
    }
}

impl Render for CodeView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The lines are in code's type, and the find bar over them in the app's, as it is over a chat.
        let lines = div()
            .size_full()
            .typeset_code(cx)
            .line_height(look::CodeLines::File.height())
            .child(Editor::new(&self.editor).with_line_number_renderer(Numbers));
        div()
            .relative()
            .size_full()
            // Escape closes the find bar wherever the keyboard is in the view, as it does over a chat.
            .on_action(cx.listener(|t, _: &Escape, window, cx| {
                if t.finding.is_some() {
                    t.close_find(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .child(lines)
            .children(self.find_bar(cx))
    }
}
