//! The worker finds a word's or a line's ends by Ghostty's rules, and copies text with Ghostty's formatter, so what's
//! highlighted is what's copied.

use serde::{Deserialize, Serialize};

use super::{Numbering, RowNumber};

/// About a frame's worth, as a picture's frame is.
pub const MOST_TEXT_BYTES: usize = 64 * 1024;

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TerminalPoint {
    #[n(1)]
    pub row: RowNumber,
    #[n(2)]
    pub col: u16,
}

/// Both ends included, in reading order.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalRange {
    #[n(1)]
    pub from: TerminalPoint,
    #[n(2)]
    pub to: TerminalPoint,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Bounds {
    #[n(1)]
    Word,
    #[n(2)]
    Line,
    /// One a newer peer knows, which has no ends.
    #[serde(other)]
    #[n(3)]
    Unknown,
}

/// The ends of a word or a line, in the numbering the terminal's rows are in now. None once they're in another
/// numbering than the one asked about, or at a cell the terminal doesn't keep, or that has no word.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TerminalBoundsReply {
    #[n(1)]
    pub numbering: Numbering,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub range: Option<TerminalRange>,
}

/// The text asked for, as Ghostty copies it: a wrapped line joined again, without the spaces at each line's end. A
/// page ends where a line does, unless one line is longer, so pages joined with a newline, but after one that `joins`,
/// make the same text as one would. Its text is kept out of `Debug`, since what a terminal shows can be a secret.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct TerminalTextReply {
    /// The numbering the terminal's rows are in now. The text is empty once that's another than the one asked about.
    #[n(1)]
    pub numbering: Numbering,
    #[n(2)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub rest: Option<TerminalPoint>,
    /// Whether the rest goes on the same line, as it does only from a line that's more than a page.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(4)]
    pub joins: bool,
}

impl std::fmt::Debug for TerminalTextReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalTextReply")
            .field("numbering", &self.numbering)
            .field("text", &format_args!("{} bytes", self.text.len()))
            .field("rest", &self.rest)
            .field("joins", &self.joins)
            .finish()
    }
}
