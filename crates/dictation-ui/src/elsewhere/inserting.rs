use crate::InsertedBy;

/// Each of its items, with the data it has of each type it offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) items: Vec<Vec<(String, Vec<u8>)>>,
}

/// How many times the clipboard has changed, which tells whether anything was copied since the app last did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Changes(pub(crate) isize);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PutBack {
    pub(crate) held: Held,
    /// Tells whether the text a paste just before put there is still all the clipboard holds.
    pub(crate) saved_at: Changes,
    pub(crate) ours: Changes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotInserted {
    #[cfg_attr(not(any(target_os = "macos", test)), expect(dead_code, reason = "Only a Mac reads another app's field"))]
    Secure,
    #[cfg_attr(not(any(target_os = "macos", test)), expect(dead_code, reason = "Only a Mac pastes into another app"))]
    CouldntPaste,
    NotHere,
}

pub(crate) type Insertion = Result<(InsertedBy, Option<PutBack>), NotInserted>;

/// What a Mac does to another app's field and to the clipboard, so a test can stand in for it.
#[cfg(any(target_os = "macos", test))]
pub(crate) trait Apps {
    type Field;

    fn focused(&self) -> Option<Self::Field>;
    fn is_secure(&self, field: &Self::Field) -> bool;
    fn value(&self, field: &Self::Field) -> Option<String>;
    /// Some apps say they did without doing it.
    fn set_selected_text(&self, field: &Self::Field, text: &str) -> bool;
    fn clipboard(&self) -> Held;
    fn put_on_clipboard(&self, text: &str) -> Option<Changes>;
    fn changes(&self) -> Changes;
    fn put_on_clipboard_again(&self, held: &Held);
    fn paste(&self) -> bool;
}

/// Inserts `text` into the focused field through Accessibility when the field's text can be read before and after, and
/// shows it went in, which leaves the clipboard alone, and otherwise by pasting it.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn insert<A: Apps>(apps: &A, text: &str) -> Insertion {
    if let Some(field) = apps.focused() {
        if apps.is_secure(&field) {
            return Err(NotInserted::Secure);
        }
        // Without its text before, a change can't be seen, and pasting after a change that went unseen would put the
        // text in twice.
        if let Some(before) = apps.value(&field)
            && apps.set_selected_text(&field, text)
            && apps.value(&field).is_some_and(|after| after != before && after.contains(text))
        {
            return Ok((InsertedBy::Accessibility, None));
        }
    }
    let saved_at = apps.changes();
    let held = apps.clipboard();
    // What the clipboard held goes back if the paste can't be posted, and if the text couldn't be put there, since
    // putting it may have cleared what was there first.
    let Some(ours) = apps.put_on_clipboard(text).filter(|_| apps.paste()) else {
        apps.put_on_clipboard_again(&held);
        return Err(NotInserted::CouldntPaste);
    };
    Ok((InsertedBy::Pasting, Some(PutBack { held, saved_at, ours })))
}

/// Puts back what was on the clipboard before pasting, and says whether it did. Something copied since is left as it
/// is.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn put_back<A: Apps>(apps: &A, PutBack { held, ours, .. }: PutBack) -> bool {
    let unchanged = apps.changes() == ours;
    if unchanged {
        apps.put_on_clipboard_again(&held);
    }
    unchanged
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::{Apps, Changes, Held, NotInserted, PutBack, insert, put_back};
    use crate::InsertedBy;

    #[derive(Default)]
    enum Focus {
        #[default]
        Nothing,
        Password,
        /// A field that won't say what text it has.
        Silent,
        Typed(String),
    }

    #[derive(Default, PartialEq)]
    enum Pasting {
        #[default]
        Pastes,
        /// What was there is cleared trying.
        CantPut,
        CantPost,
    }

    #[derive(Default)]
    struct Stands {
        field: Focus,
        /// Whether the app does as Accessibility asks, and whether it says it did.
        does: bool,
        says: bool,
        clipboard: RefCell<(Held, isize)>,
        pasting: Pasting,
        pasted: RefCell<Vec<String>>,
        set: RefCell<Option<String>>,
    }

    impl Apps for Stands {
        type Field = ();

        fn focused(&self) -> Option<()> {
            (!matches!(self.field, Focus::Nothing)).then_some(())
        }

        fn is_secure(&self, (): &()) -> bool {
            matches!(self.field, Focus::Password)
        }

        fn value(&self, (): &()) -> Option<String> {
            let Focus::Typed(typed) = &self.field else { return None };
            Some(self.set.borrow().as_ref().map_or(typed.clone(), |text| format!("{typed}{text}")))
        }

        fn set_selected_text(&self, (): &(), text: &str) -> bool {
            if self.does {
                *self.set.borrow_mut() = Some(text.to_string());
            }
            self.says
        }

        fn clipboard(&self) -> Held {
            self.clipboard.borrow().0.clone()
        }

        fn put_on_clipboard(&self, text: &str) -> Option<Changes> {
            let mut clipboard = self.clipboard.borrow_mut();
            let put = if self.pasting == Pasting::CantPut { Held::default() } else { text_alone(text) };
            *clipboard = (put, clipboard.1 + 1);
            (self.pasting != Pasting::CantPut).then_some(Changes(clipboard.1))
        }

        fn changes(&self) -> Changes {
            Changes(self.clipboard.borrow().1)
        }

        fn put_on_clipboard_again(&self, held: &Held) {
            let mut clipboard = self.clipboard.borrow_mut();
            *clipboard = (held.clone(), clipboard.1 + 1);
        }

        fn paste(&self) -> bool {
            let pastes = self.pasting == Pasting::Pastes;
            if pastes {
                let held = self.clipboard.borrow().0.clone();
                self.pasted.borrow_mut().push(String::from_utf8(held.items[0][0].1.clone()).unwrap());
            }
            pastes
        }
    }

    fn text_alone(text: &str) -> Held {
        Held { items: vec![vec![("public.utf8-plain-text".to_string(), text.as_bytes().to_vec())]] }
    }

    fn copied() -> Held {
        Held { items: vec![vec![("public.png".to_string(), vec![1, 2]), ("public.tiff".to_string(), vec![3])]] }
    }

    fn a_field(says_it_did: bool, does_it: bool) -> Stands {
        let field = Focus::Typed("Hi ".to_string());
        let clipboard = RefCell::new((copied(), 7));
        Stands { field, does: does_it, says: says_it_did, clipboard, ..Stands::default() }
    }

    #[test]
    fn a_field_that_takes_it_through_accessibility_is_never_pasted_into() {
        let apps = a_field(true, true);

        assert_eq!(insert(&apps, "Fix it."), Ok((InsertedBy::Accessibility, None)));
        assert_eq!(apps.value(&()).as_deref(), Some("Hi Fix it."));
        assert!(apps.pasted.borrow().is_empty());
        assert_eq!(*apps.clipboard.borrow(), (copied(), 7), "the clipboard is left alone");
    }

    #[test]
    fn what_accessibility_cant_put_in_or_cant_be_seen_to_is_pasted() {
        let says_but_doesnt = a_field(true, false);
        let refuses = a_field(false, false);
        let wont_say_its_text = Stands { field: Focus::Silent, ..a_field(true, true) };
        let no_field = Stands { field: Focus::Nothing, ..a_field(true, true) };

        for apps in [says_but_doesnt, refuses, wont_say_its_text, no_field] {
            let (by, put_back) = insert(&apps, "Fix it.").unwrap();

            assert_eq!(by, InsertedBy::Pasting);
            assert_eq!(*apps.pasted.borrow(), ["Fix it."]);
            assert_eq!(put_back, Some(PutBack { held: copied(), saved_at: Changes(7), ours: Changes(8) }));
        }
    }

    #[test]
    fn a_password_field_gets_nothing() {
        let apps = Stands { field: Focus::Password, ..a_field(true, true) };

        assert_eq!(insert(&apps, "hunter2"), Err(NotInserted::Secure));
        assert!(apps.set.borrow().is_none() && apps.pasted.borrow().is_empty());
        assert_eq!(*apps.clipboard.borrow(), (copied(), 7));
    }

    #[test]
    fn a_paste_that_cant_be_made_puts_the_clipboard_back_at_once() {
        for pasting in [Pasting::CantPut, Pasting::CantPost] {
            let apps = Stands { pasting, ..a_field(false, false) };

            assert_eq!(insert(&apps, "Fix it."), Err(NotInserted::CouldntPaste));
            assert_eq!(apps.clipboard.borrow().0, copied());
            assert!(apps.pasted.borrow().is_empty());
        }
    }

    #[test]
    fn the_clipboard_is_put_back_unless_something_was_copied_since() {
        let apps = a_field(false, false);
        let (_, first) = insert(&apps, "Fix it.").unwrap();
        assert!(put_back(&apps, first.unwrap()));
        assert_eq!(apps.clipboard.borrow().0, copied());

        let (_, second) = insert(&apps, "And this.").unwrap();
        apps.put_on_clipboard("copied meanwhile");
        assert!(!put_back(&apps, second.unwrap()));

        assert_eq!(apps.clipboard.borrow().0, text_alone("copied meanwhile"));
    }
}
