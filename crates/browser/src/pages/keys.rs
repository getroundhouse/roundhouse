use serde_json::{Value, json};
use tokio::time::Instant;

use super::arriving::{Acted, AfterAction};
use crate::client::CommandError;
use crate::contexts::{Tab, unless_dialog};

/// A key, by the name Playwright gives it, since models know those: `Enter`, `Tab`, `Escape`, `Backspace`, `Delete`,
/// the arrows, `PageUp`, `PageDown`, `Home`, `End`, `Space` or a character, after any of `Shift`, `Control`, `Alt` and
/// `Meta`, joined by `+`, as `Control+a` is. A key with `Control`, `Alt` or `Meta` types nothing, and a page hears it as
/// a shortcut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// As a page's `KeyboardEvent.key` has it.
    name: String,
    /// As a page's `KeyboardEvent.code` has it, empty for a character no key of a US keyboard has alone.
    code: String,
    /// The key's number on Windows, which Chrome takes for every system.
    number: u32,
    /// What it types, as Enter types `\r`, which a form takes as its submit.
    text: Option<String>,
    /// Alt 1, Control 2, Meta 4 and Shift 8, as Chrome adds them up.
    modifiers: u32,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("isn't a key's name")]
pub struct UnknownKey;

/// Each key a name gives, with its `key`, `code`, number and what it types, as Playwright's US keyboard has them.
const NAMED: [(&str, &str, &str, u32, Option<&str>); 14] = [
    ("Enter", "Enter", "Enter", 13, Some("\r")),
    ("Tab", "Tab", "Tab", 9, None),
    ("Escape", "Escape", "Escape", 27, None),
    ("Backspace", "Backspace", "Backspace", 8, None),
    ("Delete", "Delete", "Delete", 46, None),
    ("ArrowUp", "ArrowUp", "ArrowUp", 38, None),
    ("ArrowDown", "ArrowDown", "ArrowDown", 40, None),
    ("ArrowLeft", "ArrowLeft", "ArrowLeft", 37, None),
    ("ArrowRight", "ArrowRight", "ArrowRight", 39, None),
    ("PageUp", "PageUp", "PageUp", 33, None),
    ("PageDown", "PageDown", "PageDown", 34, None),
    ("Home", "Home", "Home", 36, None),
    ("End", "End", "End", 35, None),
    ("Space", " ", "Space", 32, Some(" ")),
];

const MODIFIERS: [(&str, u32); 4] = [("Alt", 1), ("Control", 2), ("Meta", 4), ("Shift", 8)];
const SHIFT: u32 = 8;

impl Key {
    pub fn parse(given: &str) -> Result<Self, UnknownKey> {
        // `+` joins the names, so a `+` at the end is the key itself.
        let (held, name) = match given.strip_suffix("++") {
            Some(held) => (Some(held), "+"),
            None if given == "+" => (None, "+"),
            None => given.rsplit_once('+').map_or((None, given), |(held, name)| (Some(held), name)),
        };
        let mut modifiers = 0;
        for held in held.map(|held| held.split('+')).into_iter().flatten() {
            let (_, bit) = MODIFIERS.iter().find(|(name, _)| *name == held).ok_or(UnknownKey)?;
            modifiers |= bit;
        }
        let mut key = Self::named(name).or_else(|| Self::character(name, modifiers)).ok_or(UnknownKey)?;
        key.modifiers = modifiers;
        if modifiers & !SHIFT != 0 {
            key.text = None;
        }
        Ok(key)
    }

    pub(super) fn enter() -> Self {
        Self::of(&NAMED[0])
    }

    fn named(name: &str) -> Option<Self> {
        NAMED.iter().find(|(named, ..)| *named == name).map(Self::of)
    }

    fn of((_, key, code, number, text): &(&str, &str, &str, u32, Option<&str>)) -> Self {
        Self {
            name: (*key).to_string(),
            code: (*code).to_string(),
            number: *number,
            text: text.map(str::to_string),
            modifiers: 0,
        }
    }

    /// A key that types one character, shifted with `Shift` as a letter is.
    fn character(name: &str, modifiers: u32) -> Option<Self> {
        let mut chars = name.chars();
        let (Some(character), None) = (chars.next(), chars.next()) else { return None };
        if character.is_control() {
            return None;
        }
        let shifted = if modifiers & SHIFT == 0 { character } else { character.to_ascii_uppercase() };
        let upper = character.to_ascii_uppercase();
        let (code, number) = match character {
            'a'..='z' | 'A'..='Z' => (format!("Key{upper}"), u32::from(upper)),
            '0'..='9' => (format!("Digit{character}"), u32::from(character)),
            _ => (String::new(), 0),
        };
        Some(Self { name: shifted.to_string(), code, number, text: Some(shifted.to_string()), modifiers })
    }

    /// The event of the key going down, or coming up.
    fn event(&self, down: bool) -> Value {
        let kind = match (down, &self.text) {
            (true, Some(_)) => "keyDown",
            // As Chrome's own name for a key down that types nothing.
            (true, None) => "rawKeyDown",
            (false, _) => "keyUp",
        };
        let mut event = json!({
            "type": kind,
            "key": self.name,
            "code": self.code,
            "windowsVirtualKeyCode": self.number,
            "modifiers": self.modifiers,
        });
        if let (true, Some(text)) = (down, &self.text) {
            event["text"] = json!(text);
            event["unmodifiedText"] = json!(text);
        }
        event
    }
}

impl Tab {
    /// Presses `key` where the page's focus is, and says what that did.
    pub async fn press(&self, key: &Key, after: AfterAction, until: Instant) -> Result<Acted, CommandError> {
        self.following(until, async || {
            let before = self.ready_to_act(until).await?;
            self.press_key(key, until).await?;
            self.after_acting(&before, after, until).await
        })
        .await
    }

    /// Chrome doesn't answer a key while a dialog it opened is open, so the press ends there.
    pub(super) async fn press_key(&self, key: &Key, until: Instant) -> Result<(), CommandError> {
        let pressing = async {
            self.send_by("Input.dispatchKeyEvent", key.event(true), until).await?;
            self.send_by("Input.dispatchKeyEvent", key.event(false), until).await
        };
        unless_dialog(pressing.await).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_read_by_playwrights_name_with_its_modifiers_and_what_it_types() {
        let read = ["Enter", "ArrowDown", "a", "Shift+a", "Control+a", "Control+Shift+K", "Space", "/", "Shift++", "7"]
            .map(|name| Key::parse(name).map(|key| (key.name, key.code, key.number, key.text, key.modifiers)));
        let unknown = ["", "Return", "Hyper+a", "Control+", "ab", "\u{7f}"].map(Key::parse);

        let text = |text: &str| Some(text.to_string());
        let key = |key: &str, code: &str, number, typed, modifiers| {
            Ok((key.to_string(), code.to_string(), number, typed, modifiers))
        };
        assert_eq!(
            read,
            [
                key("Enter", "Enter", 13, text("\r"), 0),
                key("ArrowDown", "ArrowDown", 40, None, 0),
                key("a", "KeyA", 65, text("a"), 0),
                key("A", "KeyA", 65, text("A"), 8),
                key("a", "KeyA", 65, None, 2),
                key("K", "KeyK", 75, None, 10),
                key(" ", "Space", 32, text(" "), 0),
                key("/", "", 0, text("/"), 0),
                key("+", "", 0, text("+"), 8),
                key("7", "Digit7", 55, text("7"), 0),
            ]
        );
        assert_eq!(unknown, [(); 6].map(|()| Err(UnknownKey)));
    }

    #[test]
    fn a_key_that_types_goes_down_with_its_text_and_one_that_doesnt_goes_down_raw() {
        let enter = Key::parse("Enter").unwrap();
        let tab = Key::parse("Tab").unwrap();

        assert_eq!(enter.event(true)["type"], "keyDown");
        assert_eq!((&enter.event(true)["text"], &enter.event(false)["text"]), (&json!("\r"), &Value::Null));
        assert_eq!(
            (tab.event(true)["type"].as_str(), tab.event(false)["type"].as_str()),
            (Some("rawKeyDown"), Some("keyUp"))
        );
    }
}
