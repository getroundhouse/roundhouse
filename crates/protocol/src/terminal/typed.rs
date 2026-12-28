//! What's pressed, for the worker to turn into what the program reads, since only its copy of the terminal knows the
//! modes the program set, such as the cursor keys' application mode.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Kept out of `Debug`, since it may be a password.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Typed {
    #[n(1)]
    Key(#[n(1)] KeyPress),
    #[n(2)]
    Paste {
        #[n(1)]
        text: String,
    },
    /// `lines` is negative for up. A full-screen program that asked for them reads arrow keys, and otherwise nothing is
    /// sent, since the client scrolls the history itself.
    #[n(3)]
    Wheel {
        #[n(1)]
        lines: i32,
    },
    #[n(4)]
    Text {
        #[n(1)]
        text: String,
    },
    /// One a newer peer knows, which the program is sent nothing for.
    #[serde(other)]
    #[n(5)]
    Unknown,
}

impl std::fmt::Debug for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Key(KeyPress { key: Key::Char(_), mods, .. }) => write!(f, "Key(a character, {mods:?})"),
            Self::Key(KeyPress { key, mods, .. }) => write!(f, "Key({key:?}, {mods:?})"),
            Self::Paste { text } => write!(f, "Paste({} bytes)", text.len()),
            Self::Wheel { lines } => write!(f, "Wheel({lines})"),
            Self::Text { text } => write!(f, "Text({} bytes)", text.len()),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct KeyPress {
    #[n(1)]
    pub key: Key,
    #[serde(default, skip_serializing_if = "Mods::is_none")]
    #[n(2)]
    pub mods: Mods,
    /// What the key typed, with its modifiers, such as `A` with shift, or `å` with option on a Mac.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub text: Option<String>,
    /// The modifiers that went into `text`, such as shift for `A`, so they aren't sent as well.
    #[serde(default, skip_serializing_if = "Mods::is_none")]
    #[n(4)]
    pub consumed: Mods,
}

/// A key, by what it is on a US keyboard, so a program that reads keys rather than text, such as one using the
/// kitty protocol, is told the same key on every layout. Written as one string: the character, for a key that types
/// one, and otherwise its name, such as `enter` or `f5`.
#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A key that types a character, by the one it types with no modifiers, such as `a` or `;`.
    #[n(1)]
    Char(#[n(1)] char),
    #[n(2)]
    Enter,
    #[n(3)]
    Tab,
    #[n(4)]
    Backspace,
    #[n(5)]
    Escape,
    #[n(6)]
    Space,
    #[n(7)]
    Up,
    #[n(8)]
    Down,
    #[n(9)]
    Left,
    #[n(10)]
    Right,
    #[n(11)]
    Home,
    #[n(12)]
    End,
    #[n(13)]
    PageUp,
    #[n(14)]
    PageDown,
    #[n(15)]
    Insert,
    #[n(16)]
    Delete,
    /// A function key, from 1 to 12.
    #[n(17)]
    F(#[n(1)] u8),
    /// One a newer peer knows, which the program is sent only the text of.
    #[n(18)]
    Unknown,
}

const NAMED: [(Key, &str); 15] = [
    (Key::Enter, "enter"),
    (Key::Tab, "tab"),
    (Key::Backspace, "backspace"),
    (Key::Escape, "escape"),
    (Key::Space, "space"),
    (Key::Up, "up"),
    (Key::Down, "down"),
    (Key::Left, "left"),
    (Key::Right, "right"),
    (Key::Home, "home"),
    (Key::End, "end"),
    (Key::PageUp, "page_up"),
    (Key::PageDown, "page_down"),
    (Key::Insert, "insert"),
    (Key::Delete, "delete"),
];

impl Serialize for Key {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Self::Char(typed) = self {
            return serializer.collect_str(typed);
        }
        if let Self::F(number) = self {
            return serializer.collect_str(&format_args!("f{number}"));
        }
        let name = NAMED.iter().find(|(key, _)| key == self).map_or("unknown", |(_, name)| name);
        serializer.serialize_str(name)
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let written = String::deserialize(deserializer)?;
        let mut chars = written.chars();
        if let (Some(typed), None) = (chars.next(), chars.next()) {
            return Ok(Self::Char(typed));
        }
        if let Some((key, _)) = NAMED.iter().find(|(_, name)| *name == written) {
            return Ok(*key);
        }
        let function =
            written.strip_prefix('f').and_then(|number| number.parse().ok()).filter(|n| (1..=12).contains(n));
        Ok(function.map_or(Self::Unknown, Self::F))
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is one key, held or not")]
pub struct Mods {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(1)]
    pub shift: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(2)]
    pub ctrl: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(3)]
    pub alt: bool,
    /// Command on a Mac, and the Windows key elsewhere.
    #[serde(default, skip_serializing_if = "std::ops::Not::not", rename = "super")]
    #[n(4)]
    pub super_key: bool,
}

impl Mods {
    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde's skip_serializing_if passes a reference")]
    fn is_none(&self) -> bool {
        *self == Self::default()
    }
}
