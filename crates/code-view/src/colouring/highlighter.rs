use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, InputHighlighterFactory, Rope,
};
use gpui_kit::{Context, HighlightStyle, SharedString, Window};

use super::Coloured;

/// The editor's highlighter for whatever language it shows, since the colours are worked out before they reach it.
pub(crate) fn highlighter_of(coloured: &Rc<RefCell<Coloured>>) -> InputHighlighterFactory {
    let coloured = coloured.clone();
    Rc::new(move |_| Some(Box::new(Highlighter { coloured: coloured.clone() }) as Box<dyn InputHighlighter>))
}

struct Highlighter {
    coloured: Rc<RefCell<Coloured>>,
}

impl InputHighlighter for Highlighter {
    fn language(&self) -> SharedString {
        SharedString::default()
    }

    fn update(&mut self, edit: Option<InputEdit>, _: &Rope, _: bool, _: &mut Window, _: &mut Context<EditorState>) {
        if let Some(edit) = edit {
            self.coloured.borrow_mut().edited(&[edit]);
        }
    }

    /// Edits made together are made from the last to the first, so each is where it is in the text before any of
    /// them, and they move the spans in one pass. Edits made in another order move them one at a time.
    fn update_batch(&mut self, edits: &[(InputEdit, Rope)], _: bool, _: &mut Window, _: &mut Context<EditorState>) {
        let mut coloured = self.coloured.borrow_mut();
        let from_the_last = edits.windows(2).all(|pair| pair[1].0.old_end_byte <= pair[0].0.start_byte);
        if from_the_last {
            let edits: Vec<InputEdit> = edits.iter().rev().map(|(edit, _)| *edit).collect();
            coloured.edited(&edits);
        } else {
            for (edit, _) in edits {
                coloured.edited(&[*edit]);
            }
        }
    }

    /// Each span's colour is `look`'s already, so the editor's resolver isn't asked.
    fn styles(&self, range: &Range<usize>, _: &dyn HighlightStyleResolver) -> Vec<(Range<usize>, HighlightStyle)> {
        self.coloured.borrow().styles(range)
    }

    /// Nothing folds.
    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}
