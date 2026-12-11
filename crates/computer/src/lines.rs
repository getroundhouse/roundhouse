//! What a worker and a chat's helper write to each other, a line of JSON each way, on the helper's stdin and stdout.
//! Both ends are always one build, since a worker starts its helpers from the copy of the daemon it runs from, so
//! nothing here is read by a program of another version.

use std::io;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufRead, AsyncBufReadExt as _, AsyncWrite, AsyncWriteExt as _};

/// The helper's first line, once its driver has started and, on a Mac, the chat's display is made.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "started", rename_all = "snake_case")]
pub enum Started {
    Ready,
    /// It can't use apps, saying why in a sentence a chat can show, such as that Roundhouse doesn't have Accessibility.
    Failed {
        why: String,
    },
}

/// Each line the worker writes after [`Started::Ready`], one at a time, each once the one before is answered. None
/// brings a window in front of what the person is using.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    /// Opens a new instance of the app called `app`, or at a path to its bundle, with `files` open in it, and lists its
    /// windows. On a Mac its windows go on the chat's display.
    Open {
        app: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<PathBuf>,
    },
    /// The windows of the apps this helper opened, or only of those called `app`.
    Windows {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<String>,
    },
    /// The window's elements, each with its number for the actions after, or only those whose role or name holds
    /// `find`, with their ancestors.
    Read {
        window: WindowId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
    },
    /// Clicks an element or a point.
    Click { window: WindowId, at: Spot },
    /// Types `text` where the window has its keyboard's focus, or in `into` once it's clicked.
    Type {
        window: WindowId,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into: Option<Element>,
    },
    /// Presses a key, such as `return`, or a key with modifiers, joined by `+`, such as `cmd+s`.
    PressKey { window: WindowId, key: String },
    /// Sets an element's value, such as a field's text, a slider's position, or which item a pop-up menu shows.
    SetValue { window: WindowId, element: Element, value: String },
    /// Scrolls what's under the element, or under the middle of the window.
    Scroll {
        window: WindowId,
        direction: ScrollDirection,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Element>,
    },
    /// Chooses an item in the app's menus by the titles leading to it, such as `["File", "Save As…"]`.
    ChooseMenuItem { window: WindowId, path: Vec<String> },
    /// A picture of the window, whose pixels a [`Spot::Point`] is in.
    Screenshot { window: WindowId },
}

/// The system's number for a window, as [`Action::Windows`] lists it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct WindowId(pub u64);

/// An element by its number in its window's last [`Action::Read`], where it's shown as `[n]`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct Element(pub u64);

/// Where to click: an element, or a point in the window's last [`Action::Screenshot`], in its pixels from the top left.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    Element(Element),
    Point { x: f64, y: f64 },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScrollDirection {
    Up,
    Down,
    Left,
    Right,
}

/// A PNG image in base64, as an agent is given one.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(transparent)]
pub struct Png(pub String);

/// Each line the helper writes after [`Started`], for the action before it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// What the agent is given.
    pub text: String,
    /// What the agent is shown, only for [`Action::Screenshot`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Png>,
    /// What it did, in one short sentence a chat shows as the step's line, such as "Opened TextEdit". Only the helper
    /// knows what an element's number named.
    pub summary: String,
    /// It couldn't do it, saying why in `text`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool,
}

impl Answer {
    pub fn done(summary: impl Into<String>, text: impl Into<String>) -> Self {
        Self { text: text.into(), image: None, summary: summary.into(), failed: false }
    }

    pub fn failed(summary: impl Into<String>, why: impl Into<String>) -> Self {
        Self { text: why.into(), image: None, summary: summary.into(), failed: true }
    }
}

/// Writes `line` as one line of JSON, and flushes it, so the other end can read it at once.
pub async fn write_line(output: &mut (impl AsyncWrite + Unpin), line: &impl Serialize) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(line)?;
    bytes.push(b'\n');
    output.write_all(&bytes).await?;
    output.flush().await
}

/// The next line of JSON on `input`, or `None` once it closes.
pub async fn read_line<T: DeserializeOwned>(
    input: &mut (impl AsyncBufRead + Unpin),
) -> io::Result<Option<serde_json::Result<T>>> {
    let mut line = String::new();
    Ok(match input.read_line(&mut line).await? {
        0 => None,
        _ => Some(serde_json::from_str(&line)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each end reads what the other writes, so this only pins what a person reads in a log.
    #[test]
    fn an_action_is_named_by_its_tag() {
        let action = Action::Click { window: WindowId(19665), at: Spot::Element(Element(12)) };

        let line = serde_json::to_string(&action).unwrap();

        assert_eq!(line, r#"{"action":"click","window":19665,"at":{"element":12}}"#);
        assert_eq!(serde_json::from_str::<Action>(&line).unwrap(), action);
    }
}
