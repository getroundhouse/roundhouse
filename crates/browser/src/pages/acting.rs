use serde_json::{Value, json};
use tokio::time::Instant;

use super::arriving::{Acted, AfterAction};
use super::elements::{ElementError, Found};
use super::keys::Key;
use crate::client::CommandError;
use crate::contexts::{ElementNumber, Tab, Unnumbered};

/// Why an element wasn't acted on, as a person would find it too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotActed {
    Unnumbered(Unnumbered),
    /// The page removed it, or replaced it, as a page that draws itself again does.
    Gone,
    Disabled,
    /// It isn't drawn, as one in a menu that's closed, or an option of a closed list, isn't.
    Hidden,
    /// Something else is over it, such as a notice about cookies, said as its tag and the start of its text.
    Covered(String),
    /// It isn't a field, and holds none, so typing has nowhere to go.
    TakesNoText,
    /// A click on it left the focus elsewhere, where what's typed would go.
    NotFocused,
    /// A list has no option with that label or value.
    NoOption,
    /// A box or a radio button is ticked with `true` and cleared with `false`, and was given something else.
    NotTrueOrFalse,
    /// A radio button is cleared only by choosing another.
    RadioCleared,
}

#[derive(Debug, thiserror::Error)]
pub enum ActError {
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error("the element wasn't acted on: {0:?}")]
    Not(NotActed),
}

impl From<NotActed> for ActError {
    fn from(not: NotActed) -> Self {
        Self::Not(not)
    }
}

impl From<ElementError> for ActError {
    fn from(error: ElementError) -> Self {
        match error {
            ElementError::Command(e) => Self::Command(e),
            ElementError::Unnumbered(why) => Self::Not(NotActed::Unnumbered(why)),
            ElementError::Gone => Self::Not(NotActed::Gone),
        }
    }
}

/// The kind of field `type` typed into, which says whether what was typed may be repeated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextField {
    Text,
    /// A password's field, or an element holding one, whose text is said nowhere.
    Password,
}

/// What typing did: what it typed into, and what the page did then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    pub into: TextField,
    pub acted: Acted,
}

/// `'password'` for a password's field, or one holding a field of any kind that takes text and a password's, `'text'`
/// for any other field that takes text, or holds one, as a search box's wrapper does, and `false` for the rest. The
/// click goes to the element, so which of the fields it holds gets the text isn't known before it.
const TAKES_TEXT: &str = "function() {
    const takes = (field) => field.isContentEditable || ((field instanceof HTMLTextAreaElement ||
        (field instanceof HTMLInputElement && !['button', 'checkbox', 'color', 'file', 'hidden', 'image', 'radio',
            'range', 'reset', 'submit'].includes(field.type))) && !field.readOnly);
    const fields = [this, ...this.querySelectorAll('input, textarea, [contenteditable]')].filter(takes);
    if (fields.length === 0) return false;
    return fields.some((field) => field instanceof HTMLInputElement && field.type === 'password') ? 'password' : 'text';
}";

/// Selects what's in the field the click put the focus in, so what's typed replaces it, or `false` if the focus isn't
/// in the element. A selection is made rather than a key pressed, since the key for it differs by system.
const SELECTS_ALL: &str = "function() {
    let focused = document.activeElement;
    while (focused && focused.shadowRoot && focused.shadowRoot.activeElement) focused = focused.shadowRoot.activeElement;
    if (!focused || !(focused === this || this.contains(focused))) return false;
    if (typeof focused.select === 'function') {
        focused.select();
    } else {
        const all = document.createRange();
        all.selectNodeContents(focused);
        getSelection().removeAllRanges();
        getSelection().addRange(all);
    }
    return true;
}";

impl Tab {
    /// Clicks the element `number` numbers, where it's the top thing, as a person's mouse does, and says what that did.
    pub async fn click(&self, number: ElementNumber, after: AfterAction, until: Instant) -> Result<Acted, ActError> {
        self.following(until, async || {
            let before = self.ready_to_act(until).await?;
            let found = self.element(number, until).await?;
            let at = self.point_at(&found, until).await?;
            self.click_at(at, until).await?;
            Ok(self.after_acting(&before, after, until).await?)
        })
        .await
    }

    /// Clicks the field `number` numbers, puts `text` in place of what's in it as a person types, and with `submit`
    /// presses Enter, and says what that did.
    pub async fn type_text(
        &self,
        number: ElementNumber,
        text: &str,
        submit: bool,
        after: AfterAction,
        until: Instant,
    ) -> Result<Typed, ActError> {
        self.following(until, async || {
            let before = self.ready_to_act(until).await?;
            let found = self.element(number, until).await?;
            let into = self.text_field(&found, until).await?;
            if self.type_into(&found, text, until).await? && submit {
                self.press_key(&Key::enter(), until).await?;
            }
            Ok(Typed { into, acted: self.after_acting(&before, after, until).await? })
        })
        .await
    }

    /// Which kind of field the element is, or holds, or that it takes no text.
    pub(super) async fn text_field(&self, found: &Found, until: Instant) -> Result<TextField, ActError> {
        match self.call_on(found, TAKES_TEXT, until).await?.as_str() {
            Some("password") => Ok(TextField::Password),
            Some("text") => Ok(TextField::Text),
            _ => Err(NotActed::TakesNoText.into()),
        }
    }

    /// Clicks the field [`Tab::text_field`] found, selects what's in it and types `text` over it. `false` if a dialog
    /// the click opened holds the page, so nothing was typed.
    pub(super) async fn type_into(&self, found: &Found, text: &str, until: Instant) -> Result<bool, ActError> {
        let at = self.point_at(found, until).await?;
        self.click_at(at, until).await?;
        match self.unless_dialog(self.call_on(found, SELECTS_ALL, until)).await? {
            None => return Ok(false),
            Some(Value::Bool(true)) => {}
            Some(_) => return Err(NotActed::NotFocused.into()),
        }
        // Chrome types it where the focus is, in a frame from another site too, and an empty text clears what's
        // selected.
        let typing = self.send_by("Input.insertText", json!({ "text": text }), until);
        Ok(self.unless_dialog(typing).await?.is_some())
    }

    /// Moves the mouse to `at`, presses its button and lets it go. Chrome doesn't answer the release while a dialog the
    /// click opened is open, so the click ends there.
    pub(super) async fn click_at(&self, (x, y): (f64, f64), until: Instant) -> Result<(), CommandError> {
        let clicking = async {
            for (kind, button, buttons) in
                [("mouseMoved", "none", 0), ("mousePressed", "left", 1), ("mouseReleased", "left", 0)]
            {
                let event =
                    json!({ "type": kind, "x": x, "y": y, "button": button, "buttons": buttons, "clickCount": 1 });
                self.send_by("Input.dispatchMouseEvent", event, until).await?;
            }
            Ok(())
        };
        self.unless_dialog(clicking).await.map(|_| ())
    }
}
