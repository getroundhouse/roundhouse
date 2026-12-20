//! A view whose host saves what's typed in it: the view says when the text is typed and when the keyboard leaves, and
//! takes a newer text in under what's typed. Saving is the host's, so nothing here knows what's done with the text.

use gpui_kit::base::input::{InputEvent, LineEnding, TabSize};
use gpui_kit::{Context, EventEmitter, SharedString, Window};

use super::{CodeView, Edits};
use crate::style::TAB;

/// What a view says about the person's typing, while it's editable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeViewEvent {
    /// They typed, pasted, cut or undid, and [`CodeView::text`] has what it made.
    Edited,
    /// The keyboard left the lines and their find bar, or the window went to the background with it on them.
    KeyboardLeft,
}

impl EventEmitter<CodeViewEvent> for CodeView {}

/// A newer text to put in place of the one a view shows, as the edits that make it of that one, which
/// [`Replacement::between`] works out off the main thread, as they take as long as comparing the two texts.
pub struct Replacement {
    /// How long the text it's made from is, which the view's should be.
    from: usize,
    text: SharedString,
    edits: Edits,
}

impl Replacement {
    pub fn between(shown: &str, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        Self { from: shown.len(), edits: crate::in_place::edits(shown, &text), text }
    }
}

impl CodeView {
    /// Lets the person type in its lines, which draw a caret. It has one side, as a diff's two sides can't be edited.
    /// Enter and a paste write a line break as the text's first line ends, and Tab and a new level of indentation are
    /// a tab where the text's first indented line starts with one, and four spaces otherwise, so the lines the person
    /// didn't type stay as they were. A bracket or quote typed is only that, with nothing typed after it.
    pub fn set_editable(&mut self, editable: bool, window: &mut Window, cx: &mut Context<Self>) {
        debug_assert_eq!(self.sides.len(), 1, "one side to type in");
        self.editable = editable;
        self.sides[0].editor.update(cx, |editor, cx| {
            editor.set_readonly(!editable, cx);
            editor.set_auto_close(false, window, cx);
        });
        self.type_as_written(0, cx);
    }

    pub fn is_editable(&self) -> bool {
        self.editable
    }

    /// Puts `replacement` in place of the text the view shows, which it was made from, as the person typed nothing
    /// since. The caret, what's selected and where it's scrolled to stay with the text around them, and what was typed
    /// can still be undone where the replacement didn't touch it.
    pub fn put_in(&mut self, replacement: Replacement, window: &mut Window, cx: &mut Context<Self>) {
        let Replacement { from, text, edits } = replacement;
        debug_assert_eq!(self.sides[0].editor.read(cx).text().len(), from, "made from the text the view shows");
        if edits.is_empty() {
            return;
        }
        self.clear_link(cx);
        let side = &mut self.sides[0];
        side.editor.update(cx, |editor, cx| editor.apply_edits(&edits, window, cx));
        side.text = text.clone();
        let language = side.language.clone();
        crate::finding::text_put(self, 0, Some(&edits), cx);
        self.type_as_written(0, cx);
        self.colour(0, text, None, language, cx);
    }

    /// What an editor says about what's done in it.
    pub(super) fn editor_says(&mut self, ix: usize, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change if self.editable => self.typed(ix, cx),
            InputEvent::Blur => self.keyboard_may_have_left(window, cx),
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Focus => {}
        }
    }

    /// The keyboard left the editor or the find bar, maybe for the other.
    pub(crate) fn keyboard_may_have_left(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.editable && !self.has_the_keyboard(window, cx) {
            cx.emit(CodeViewEvent::KeyboardLeft);
        }
    }

    /// The window went to the background, or came back.
    pub(super) fn window_activated(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.editable && !window.is_window_active() && self.has_the_keyboard(window, cx) {
            cx.emit(CodeViewEvent::KeyboardLeft);
        }
    }

    /// What's typed is coloured again off the main thread, keeping the colours, moved with the text, until then, and
    /// the match the find bar shows stays where it was.
    fn typed(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.clear_link(cx);
        let side = &mut self.sides[ix];
        let text = side.editor.read(cx).value();
        side.text = text.clone();
        let language = side.language.clone();
        crate::finding::text_put(self, ix, Some(&Edits::new()), cx);
        self.colour(ix, text, None, language, cx);
        cx.emit(CodeViewEvent::Edited);
    }

    /// A line break, a tab or a level of indentation typed is written as the text shown writes them.
    pub(super) fn type_as_written(&mut self, ix: usize, cx: &mut Context<Self>) {
        if !self.editable {
            return;
        }
        let side = &self.sides[ix];
        let (line_ending, hard_tabs) = (LineEnding::of(&side.text), indents_with_tabs(&side.text));
        side.editor.update(cx, |editor, cx| {
            editor.set_line_ending(Some(line_ending));
            editor.set_tab_size(TabSize { hard_tabs, ..TAB }, cx);
        });
    }
}

/// Whether the first indented line of `text` starts with a tab.
fn indents_with_tabs(text: &str) -> bool {
    text.lines().find_map(|line| line.chars().next().filter(|first| *first == '\t' || *first == ' ')) == Some('\t')
}
