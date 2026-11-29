//! Putting text into another app's field on a Mac, in the order `inserting` decides, through Accessibility and the
//! clipboard.

use super::{accessibility, clipboard};
use crate::elsewhere::inserting::{self, Apps, Changes, Held, Insertion, PutBack};

/// This Mac's Accessibility and clipboard.
struct Mac;

impl Apps for Mac {
    type Field = accessibility::Field;

    fn focused(&self) -> Option<Self::Field> {
        accessibility::focused()
    }

    fn is_secure(&self, field: &Self::Field) -> bool {
        accessibility::is_secure(field)
    }

    fn value(&self, field: &Self::Field) -> Option<String> {
        accessibility::value(field)
    }

    fn set_selected_text(&self, field: &Self::Field, text: &str) -> bool {
        accessibility::set_selected_text(field, text)
    }

    fn clipboard(&self) -> Held {
        clipboard::held()
    }

    fn put_on_clipboard(&self, text: &str) -> Option<Changes> {
        clipboard::put(text)
    }

    fn changes(&self) -> Changes {
        clipboard::changes()
    }

    fn put_on_clipboard_again(&self, held: &Held) {
        clipboard::put_again(held);
    }

    fn paste(&self) -> bool {
        clipboard::paste()
    }
}

/// Puts `text` into the field that has focus, as `inserting::insert` says.
pub(crate) fn insert(text: &str) -> Insertion {
    inserting::insert(&Mac, text)
}

/// Puts back what the clipboard held, as `inserting::put_back` says.
pub(crate) fn put_back(put_back: PutBack) {
    inserting::put_back(&Mac, put_back);
}
