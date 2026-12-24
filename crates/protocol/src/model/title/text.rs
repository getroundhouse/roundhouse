use serde::{Deserialize, Deserializer, Serialize};

use crate::short_text::{first_line, one_line};

/// One line of single spaces, never empty, with no control characters and none that hide or reorder text. Every way to
/// make one tidies the text first, but for the hub's reading of one it stored.
#[rrpc::message(transparent)]
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(transparent)]
pub struct Title(#[cbor(decode_with = "tidied")] pub(super) String);

fn tidied<C>(decoder: &mut rrpc::minicbor::Decoder<'_>, _: &mut C) -> Result<String, rrpc::minicbor::decode::Error> {
    Title::tidied(decoder.str()?)
        .map(|title| title.0)
        .ok_or_else(|| rrpc::minicbor::decode::Error::message(TitleError::Empty))
}

impl Title {
    /// Room for a sentence, though a sidebar row shows far less. Past this it's more likely a paste by mistake.
    pub const MOST_TYPED_CHARS: usize = 120;

    /// Line breaks become spaces, so a pasted one can't reach a sidebar row.
    pub fn typed(text: &str) -> Result<Self, TitleError> {
        let title = Self::tidied(text).ok_or(TitleError::Empty)?;
        if title.0.chars().count() > Self::MOST_TYPED_CHARS {
            return Err(TitleError::TooLong { most: Self::MOST_TYPED_CHARS });
        }
        Ok(title)
    }

    /// Cut at a word if it's long. A prompt titles its chat this way, and so does a model asked for a title, in case it
    /// rambles.
    pub fn from_first_line(text: &str) -> Option<Self> {
        const MOST: usize = 48;
        first_line(text, MOST).map(Self)
    }

    /// Its length isn't checked, so one the hub stored long, as an earlier build could, still reads.
    pub fn tidied(text: &str) -> Option<Self> {
        let words = one_line(text, usize::MAX);
        (!words.is_empty()).then_some(Self(words))
    }

    /// Takes `text` as it was stored, not tidied again, since reading it by today's rule would make one stored under an
    /// older rule unreadable, or change it. A client tidies it as it reads it off the wire. Only the hub's store calls
    /// this.
    pub fn stored(text: String) -> Self {
        Self(text)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// One with nothing left once tidied reads as no title, rather than failing the whole record.
    pub(crate) fn deserialize_optional<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Self>, D::Error> {
        Ok(Option::<String>::deserialize(from)?.as_deref().and_then(Self::tidied))
    }

    pub(crate) fn decode_optional<C>(
        decoder: &mut rrpc::minicbor::Decoder<'_>,
        _: &mut C,
    ) -> Result<Option<Self>, rrpc::minicbor::decode::Error> {
        Ok(decoder.decode::<Option<&str>>()?.and_then(Self::tidied))
    }
}

impl std::ops::Deref for Title {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Title {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The message is what the person sees.
#[derive(thiserror::Error, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleError {
    #[error("a title can't be empty")]
    Empty,
    #[error("a title can be at most {most} characters")]
    TooLong { most: usize },
}

/// Where a title came from, so one typed by hand is replaced only when someone asks for a new one.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TitleSource {
    /// A first line stays the title until a generated one replaces it. Also what a record with no title says.
    #[default]
    #[n(1)]
    FirstLine,
    #[n(2)]
    Generated,
    #[n(3)]
    ByHand,
    /// Treated like [`TitleSource::ByHand`], so a title nobody can account for is left alone.
    #[serde(other)]
    #[n(4)]
    Unknown,
}
