use gpui_kit::{AppContext as _, Context, Window};

use super::CodeView;
use crate::colouring::Coloured;
use crate::in_place;
use crate::lines::{Colours, Lines};

impl CodeView {
    /// Shows `lines`. Lines shown again are changed by edits from what shows, so what's selected and where it's
    /// scrolled to stay with the text around them, and the colours stay until the new ones are worked out.
    pub fn show(&mut self, lines: Lines, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.editor.read(cx).text().clone();
        if shown.len() == 0 {
            self.changing = None;
            self.editor.update(cx, |editor, cx| editor.set_value(lines.text.clone(), window, cx));
            return self.colour(lines, cx);
        }
        let new = lines.text.clone();
        let changes = cx.background_spawn(async move { in_place::edits(&shown.to_string(), &new) });
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let edits = changes.await;
            let _ = this.update_in(cx, |t, window, cx| {
                t.editor.update(cx, |editor, cx| editor.apply_edits(&edits, window, cx));
                t.colour(lines, cx);
            });
        }));
    }

    /// Colours the text `lines` has once it shows, with what's worked out already or, off the main thread, what
    /// isn't, keeping the colours that show until then.
    fn colour(&mut self, lines: Lines, cx: &mut Context<Self>) {
        let Lines { text, colours, coloured } = lines;
        if let Some(coloured) = coloured {
            self.colouring = None;
            return self.set_coloured(coloured, cx);
        }
        let Colours::Language(language) = colours else { return };
        self.colouring = Some(cx.spawn(async move |this, cx| {
            let coloured = cx.background_spawn(async move { Coloured::new(look::highlight(&language, &text)) }).await;
            let _ = this.update(cx, |t, cx| t.set_coloured(coloured, cx));
        }));
    }

    fn set_coloured(&mut self, coloured: Coloured, cx: &mut Context<Self>) {
        *self.coloured.borrow_mut() = coloured;
        self.editor.update(cx, |_, cx| cx.notify());
    }
}
