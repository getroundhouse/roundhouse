//! The tools that act on a page as a person would, each on an element `snapshot` numbered or where the focus is, and
//! each answered by what the action did, as `navigate` is.

use protocol::worker::BrowserToolName;
use serde_json::{Value, json};

use crate::tools::definition::{Does, definition};

pub(crate) const CLICK: &str = BrowserToolName::Click.name();
pub(crate) const TYPE: &str = BrowserToolName::Type.name();
pub(crate) const FILL_FORM: &str = BrowserToolName::FillForm.name();
pub(crate) const PRESS_KEY: &str = BrowserToolName::PressKey.name();
pub(crate) const SCROLL: &str = BrowserToolName::Scroll.name();
pub(crate) const HANDLE_DIALOG: &str = BrowserToolName::HandleDialog.name();

const CLICK_DESCRIPTION: &str = "Clicks an element `snapshot` numbered, as a person's mouse would, where nothing \
    covers it, once it's scrolled into view. Says what that did, as `navigate` does: whether a page loaded, with its \
    text, or the page changed in place or stayed as it was, and any tab or dialog it opened. Says why if it couldn't, \
    such as something over the element.";

const TYPE_DESCRIPTION: &str = "Clicks a field `snapshot` numbered and types `text` in place of what it holds, as a \
    person would, then with `submit` presses Enter, as a search box takes. Says what that did, as `click` does.";

const FILL_FORM_DESCRIPTION: &str = "Fills fields `snapshot` numbered, in turn, as a person would: text is typed in \
    place of what a field holds, a box or a radio button is ticked with `true` and cleared with `false`, and a list's \
    option is chosen by its label, text or value. Submits nothing. Says which fields couldn't be filled and why, then \
    what the page did, as `click` does.";

const PRESS_KEY_DESCRIPTION: &str = "Presses a key where the focus is in this chat's tab, as a person's keyboard would, \
    such as Enter to submit, Escape to close a menu, or ArrowDown to move through a list. Says what that did, as \
    `click` does.";

const SCROLL_DESCRIPTION: &str = "Scrolls this chat's tab by most of what its window shows: the part of the page in the \
    middle of the window if it scrolls by itself, as a list in a pane does, or else the page. Says how far it moved and \
    how far through it is, then what the page did, such as showing more results.";

const HANDLE_DIALOG_DESCRIPTION: &str = "Answers the dialog open in this chat's tab, an alert, a confirmation, a \
    prompt, or a question whether to leave the page, which holds the page until it's answered: `accept` true for OK, \
    false for Cancel, with `promptText` typed into a prompt. Says what the page did then, as `click` does.";

/// An element, by the number `snapshot` gave it.
fn element() -> Value {
    json!({ "type": "integer", "minimum": 1, "description": "The element's number, as `snapshot` lists it." })
}

/// `fill_form`'s fields, each an element and its value.
fn fields() -> Value {
    json!({
        "type": "array",
        "minItems": 1,
        "items": {
            "type": "object",
            "properties": {
                "element": element(),
                "value": {
                    "type": "string",
                    "description": "The text to type, `true` or `false` for a box or a radio button, or a list's option.",
                },
            },
            "required": ["element", "value"],
            "additionalProperties": false,
        },
    })
}

pub(super) fn definitions() -> [Value; 6] {
    [
        definition(CLICK, "Click", CLICK_DESCRIPTION, &json!({ "element": element() }), &["element"], Does::Acts),
        definition(
            TYPE,
            "Type into a field",
            TYPE_DESCRIPTION,
            &json!({
                "element": element(),
                "text": { "type": "string", "description": "What the field is to hold." },
                "submit": { "type": "boolean", "description": "Whether to press Enter after." },
            }),
            &["element", "text"],
            Does::Acts,
        ),
        definition(
            FILL_FORM,
            "Fill a form",
            FILL_FORM_DESCRIPTION,
            &json!({ "fields": fields() }),
            &["fields"],
            Does::Acts,
        ),
        definition(
            PRESS_KEY,
            "Press a key",
            PRESS_KEY_DESCRIPTION,
            &json!({ "key": {
                "type": "string",
                "description": "A character, such as `a`, or a key's name, such as `Enter`, `Tab`, `Escape`, \
                    `Backspace` or `ArrowDown`, after any of `Alt`, `Control`, `Meta` and `Shift` joined by `+`, as \
                    `Control+a`.",
            } }),
            &["key"],
            Does::Acts,
        ),
        definition(
            SCROLL,
            "Scroll",
            SCROLL_DESCRIPTION,
            &json!({ "direction": { "type": "string", "enum": ["up", "down", "left", "right"] } }),
            &["direction"],
            Does::MovesFurther,
        ),
        definition(
            HANDLE_DIALOG,
            "Answer a dialog",
            HANDLE_DIALOG_DESCRIPTION,
            &json!({
                "accept": { "type": "boolean", "description": "`true` for OK, `false` for Cancel." },
                "promptText": { "type": "string", "description": "What to type into a prompt before it's accepted." },
            }),
            &["accept"],
            Does::Acts,
        ),
    ]
}
