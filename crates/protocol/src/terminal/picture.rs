//! Sent as the rows the receiver lacks, so one on a slow link is sent the newest screen rather than all that came
//! between.

use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

use super::rows::{CellColor, Numbering, RowNumber, TerminalRow, is_false};
use super::size::TerminalSize;

/// One frame of a picture. A picture too big for a frame is sent in several, each with the same numbering, size, top,
/// first and `kept_from`, and the cursor and state on the last, which is `whole`. A receiver draws only a whole one.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TerminalPicture {
    pub numbering: Numbering,
    pub size: TerminalSize,
    pub top: RowNumber,
    /// The oldest row of history the terminal keeps.
    pub first: RowNumber,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<RowRun>,
    /// The rows the receiver holds above `top` are the terminal's history from this number on, and it lets go of those
    /// before it. A receiver also lets go of the rows on its screen when it's sent another numbering or reconnects,
    /// since they could have changed before they left the screen.
    pub kept_from: RowNumber,
    #[serde(default, skip_serializing_if = "is_false")]
    pub whole: bool,
    /// Sent from nothing, on each frame of the picture. The receiver first lets go of all it holds of the terminal,
    /// and of any picture it was gathering, since those were for a watch that has ended.
    #[serde(default, skip_serializing_if = "is_false")]
    pub fresh: bool,
    /// On a whole picture, while the cursor shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<TerminalCursor>,
    /// On a whole picture, when it changed since the receiver's last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ScreenState>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RowRun {
    pub from: RowNumber,
    pub rows: Vec<RowJson>,
}

/// A row as JSON, so a hub keeps it and passes it on without knowing what's in it, and two copies of a row are compared
/// as text.
#[derive(Clone, Debug)]
pub struct RowJson(Arc<RawValue>);

impl RowJson {
    pub fn new(row: &TerminalRow) -> Result<Self, serde_json::Error> {
        serde_json::value::to_raw_value(row).map(|json| Self(Arc::from(json)))
    }

    /// A blank row for one this build can't read.
    #[must_use]
    pub fn row(&self) -> TerminalRow {
        serde_json::from_str(self.0.get()).unwrap_or_default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.0.get().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.get().is_empty()
    }
}

impl PartialEq for RowJson {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.get() == other.0.get()
    }
}

impl Eq for RowJson {}

impl Serialize for RowJson {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// Read as a JSON value and written again, since a frame's tag comes inside it, so serde holds what it reads of a frame
/// before it knows the frame's kind, and a raw value can't be read from what serde holds.
impl<'de> Deserialize<'de> for RowJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let json = serde_json::value::to_raw_value(&value).map_err(serde::de::Error::custom)?;
        Ok(Self(Arc::from(json)))
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalCursor {
    /// A wide character's first column when it's on either of its cells.
    pub col: u16,
    pub row: u16,
    pub shape: CursorShape,
    #[serde(default, skip_serializing_if = "is_false")]
    pub blinking: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CursorShape {
    Block,
    BlockHollow,
    Bar,
    Underline,
    /// One a newer peer knows, drawn as a block.
    #[serde(other)]
    Unknown,
}

/// Sent whole, whenever any of it changes.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct ScreenState {
    /// Whether a full-screen program's screen shows, which has no history, rather than the shell's.
    #[serde(default, skip_serializing_if = "is_false")]
    pub program: bool,
    pub wheel: Wheel,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The colours of the palette the program changed, which a client draws in place of `DEFAULT_PALETTE`'s.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub palette: Vec<PaletteColor>,
    /// The colours of a cell that sets none, and of the cursor, where the program set them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground: Option<CellColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<CellColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_color: Option<CellColor>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reverse: bool,
}

/// What a turn of the mouse wheel does, so a client decides at once whether it scrolls its own view.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Wheel {
    #[default]
    Scrolls,
    Arrows,
    /// Nothing, since the program asked for the mouse, until the mouse is sent to programs.
    Program,
    /// One a newer peer knows, which scrolls the history.
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteColor {
    #[serde(rename = "i")]
    pub index: u8,
    #[serde(rename = "c")]
    pub color: CellColor,
}
