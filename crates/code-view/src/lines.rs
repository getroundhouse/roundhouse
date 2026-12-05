use gpui_kit::SharedString;

use crate::colouring::Coloured;

/// Up to this, a language's colours are worked out before the lines show, so they show in colour from their first
/// frame. Above it, they show plain first, since working the colours out takes a noticeable moment.
const COLOURED_AT_ONCE_UP_TO: usize = 64 * 1024;
/// Above this, lines stay plain, since colouring them would take seconds.
pub const COLOURED_UP_TO: usize = 1024 * 1024;

/// How a text is coloured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Colours {
    Plain,
    /// In a language's colours, by its name or a file's extension, as `look::language` gives it. A language with no
    /// grammar is plain.
    Language(SharedString),
}

/// A text to show, and how it's coloured.
pub struct Lines {
    pub(crate) text: SharedString,
    pub(crate) colours: Colours,
    /// `None` while they're still to be worked out.
    pub(crate) coloured: Option<Coloured>,
}

impl Lines {
    /// Works out the colours of a small text, which waits for the highlighter, so it's for a background thread. A
    /// text over [`COLOURED_UP_TO`] is plain.
    pub fn new(text: impl Into<SharedString>, colours: Colours) -> Self {
        let text = text.into();
        let colours = if text.len() > COLOURED_UP_TO { Colours::Plain } else { colours };
        let coloured = match &colours {
            Colours::Plain => Some(Coloured::default()),
            Colours::Language(_) if text.len() > COLOURED_AT_ONCE_UP_TO => None,
            Colours::Language(language) => Some(Coloured::new(look::highlight(language, &text))),
        };
        Self { text, colours, coloured }
    }

    pub fn text(&self) -> SharedString {
        self.text.clone()
    }
}
