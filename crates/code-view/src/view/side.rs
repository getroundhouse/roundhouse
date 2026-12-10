use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::Scrollbar;
use gpui_kit::base::input::{
    Editor, EditorScrollbarContext, EditorState, InputEvent, LineDecorationCollection, RangeDecorationCollection,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _, SharedString,
    Styled as _, Subscription, Task, Window, div,
};
use look::{Lined as _, Typeset as _};

use super::{CodeView, LongLines};
use crate::colouring::{Coloured, highlighter_of};
use crate::feed::{Feed, Heights, Labels, Tints};
use crate::layered::{Drawn, LineControl};
use crate::style::{TAB, editor_style, paddings};

/// One editor of a view, and what it shows: the only one, or the old lines or the new side by side.
pub(crate) struct Side {
    pub(crate) editor: Entity<EditorState>,
    /// What the editor's highlighter colours the text with.
    pub(crate) coloured: Rc<RefCell<Coloured>>,
    /// The text last put in, which lines shown with the same text are shown at once beside.
    pub(crate) text: SharedString,
    /// The language its colours are worked out in, which what's typed is coloured in again.
    pub(super) language: Option<SharedString>,
    pub(crate) feed: Rc<Feed>,
    pub(super) tints: LineDecorationCollection,
    pub(super) words: RangeDecorationCollection,
    /// Working out the colours of the text put in last, off the main thread. Putting in another drops it.
    pub(super) colouring: Option<Task<()>>,
    _focusing: Subscription,
    _typing: Subscription,
}

impl Side {
    /// The side at `ix`, which tells the view when it gets the keyboard.
    pub(super) fn new(ix: usize, long_lines: LongLines, window: &mut Window, cx: &mut Context<CodeView>) -> Self {
        let coloured = Rc::new(RefCell::new(Coloured::default()));
        let (highlighter, style) = (highlighter_of(&coloured), editor_style(cx));
        let feed = Rc::new(Feed::default());
        let mut collections = None;
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx);
            editor.set_readonly(true, cx);
            // Find is the app's own bar, so the editor leaves the key to it.
            editor.set_searchable(false, cx);
            editor.set_soft_wrap(long_lines == LongLines::Wrap, window, cx);
            editor.set_folding(false, window, cx);
            editor.set_indent_guides(false, window, cx);
            editor.set_tab_size(TAB, cx);
            editor.set_editor_style(style);
            editor.set_editor_paddings(paddings());
            editor.set_highlighter_factory(highlighter, cx);
            let tints = editor.create_line_decorations_collection(Rc::new(Tints(feed.clone())), cx);
            collections = Some((tints, editor.create_range_decorations_collection(Vec::new(), cx)));
            editor
        });
        let Some((tints, words)) = collections else { unreachable!("made with the editor") };
        let focus = editor.focus_handle(cx);
        let focusing = cx.on_focus(&focus, window, move |t, window, cx| t.focus_on(ix, window, cx));
        let typing = cx.subscribe_in(&editor, window, move |t, _, event: &InputEvent, window, cx| {
            t.editor_says(ix, event, window, cx);
        });
        Self {
            editor,
            coloured,
            text: SharedString::default(),
            language: None,
            feed,
            tints,
            words,
            colouring: None,
            _focusing: focusing,
            _typing: typing,
        }
    }

    /// Side by side, the left editor has only its sideways scrollbar, since the right one's up and down serves both.
    pub(super) fn scroll_sideways_only(&self, only: bool, cx: &mut App) {
        let renderer = only.then(|| Rc::new(sideways_only) as _);
        self.editor.update(cx, |editor, _| editor.set_scrollbar_renderer(renderer));
    }

    /// The editor as it's drawn, and what's drawn over it, the second of two with a line between them.
    pub(super) fn drawn(
        &self,
        second: bool,
        heights: &Rc<RefCell<Heights>>,
        control: Option<LineControl>,
        window: &Window,
        cx: &App,
    ) -> Drawn {
        let renderer = Labels(self.feed.clone());
        let drawn: AnyElement = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .typeset_code(window, cx)
            .line_height(look::CodeLines::File.height(window))
            .when(second, |side| side.line_left(cx))
            .child(Editor::new(&self.editor).with_line_number_renderer(renderer))
            .into_any_element();
        Drawn {
            editor: self.editor.clone(),
            element: drawn,
            feed: self.feed.clone(),
            heights: heights.clone(),
            control,
        }
    }
}

#[expect(clippy::needless_pass_by_value, reason = "the kit hands its scrollbar renderer the context")]
fn sideways_only(scrolled: EditorScrollbarContext, _: &mut Window, _: &mut App) -> AnyElement {
    Scrollbar::horizontal(&scrolled).placement(scrolled.placement()).into_any_element()
}
