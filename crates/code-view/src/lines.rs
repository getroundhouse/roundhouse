use gpui_kit::{Hsla, SharedString};

use crate::colouring::Coloured;
use crate::feed::Feed;

/// Up to this, a language's colours are worked out before the lines show, so they show in colour from their first
/// frame. Above it, they show plain first, since working the colours out takes a noticeable moment.
const COLOURED_AT_ONCE_UP_TO: usize = 64 * 1024;
/// Keep a ceiling on the text a parser takes even if it can finish within the time budget.
pub const COLOURED_UP_TO: usize = 6 * 1024 * 1024;

/// How a text is coloured.
#[derive(Clone, Debug, PartialEq)]
pub enum Colours {
    Plain,
    /// In a language's colours, by its name or a file's extension, as `look::language` gives it. A language with no
    /// grammar is plain.
    Language(SharedString),
    /// In the colours the host worked out, by their bytes in the text, in order and apart, such as a text made of
    /// lines from two versions of a file, each coloured as its own version.
    Given(look::Spans<Hsla>),
}

/// A text to show, how it's coloured, and what's shown beside it.
pub struct Lines {
    pub(crate) text: SharedString,
    /// `None` while they're still to be worked out.
    pub(crate) coloured: Option<Coloured>,
    /// The language its colours are worked out in, which they're still to be worked out in where `coloured` is `None`,
    /// and which text typed into it is coloured in again.
    pub(crate) language: Option<SharedString>,
    pub(crate) feed: Feed,
}

impl Lines {
    /// Works out the colours of a small text in a language, which waits for the highlighter, so it's for a
    /// background thread. A text over [`COLOURED_UP_TO`] in a language is plain, and colours given are kept whatever
    /// its size.
    pub fn new(text: impl Into<SharedString>, colours: Colours) -> Self {
        let text = text.into();
        let (coloured, language) = match colours {
            Colours::Plain => (Some(Coloured::default()), None),
            Colours::Language(_) if text.len() > COLOURED_UP_TO => (Some(Coloured::default()), None),
            Colours::Language(language) if text.len() > COLOURED_AT_ONCE_UP_TO => (None, Some(language)),
            Colours::Language(language) => {
                (Some(Coloured::new(look::highlight_file(&language, &text))), Some(language))
            }
            Colours::Given(spans) => (Some(Coloured::new(spans)), None),
        };
        Self { text, coloured, language, feed: Feed::default() }
    }

    /// With `feed` shown beside it, which is numbered by its lines. Its keys, if it has any, are one for each line,
    /// since lines shown again are matched by them.
    #[must_use]
    pub fn with_feed(self, feed: Feed) -> Self {
        let lines = crate::in_place::line_count(&self.text);
        assert!(feed.keys.is_empty() || feed.keys.len() == lines, "{} keys for {lines} lines", feed.keys.len());
        Self { feed, ..self }
    }

    pub fn text(&self) -> SharedString {
        self.text.clone()
    }

    /// What's shown beside it.
    pub fn feed(&self) -> &Feed {
        &self.feed
    }
}
