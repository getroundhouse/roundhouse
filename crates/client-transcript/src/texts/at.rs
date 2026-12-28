use protocol::model::Seq;

use crate::find::Part;

/// Ordered as the chat is, since a row draws its blocks in order, and a block its texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct TextAt {
    pub(crate) of: Of,
    pub(crate) block: usize,
    pub(crate) among: Among,
}

impl TextAt {
    pub(crate) fn only(seq: Seq, block: usize) -> Self {
        Self { of: Of::Event(seq), block, among: Among::Only }
    }

    pub(crate) fn first_of(of: Of) -> Self {
        Self { of, block: 0, among: Among::Only }
    }

    /// The `n`th text a proposal's page draws, which are all the first block's, since the page is drawn as one.
    pub(crate) fn on_page(n: usize) -> Self {
        Self { of: Of::Document(0), block: n, among: Among::Only }
    }

    /// The `n`th text the end of the chat draws, in the order it draws them: what the agent is still writing, then the
    /// prompts it hasn't read yet.
    pub(crate) fn at_the_end(n: usize) -> Self {
        Self { of: Of::Tail, block: n, among: Among::Only }
    }
}

/// Ordered as the chat is: the subagent tab's head above its first row, the rows, the end of the chat, and the tab's
/// foot below that. `Document` is one of the blocks of a page that isn't a chat, by its place among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Of {
    Head,
    Event(Seq),
    Tail,
    Foot,
    Document(usize),
}

impl From<Seq> for Of {
    fn from(seq: Seq) -> Self {
        Self::Event(seq)
    }
}

impl Of {
    /// What's drawn anywhere else is recorded, but for a working subagent's words in its call's row, which the hub cuts
    /// short, so it's parsed whole each time it says more.
    pub(crate) fn can_go_on(self) -> bool {
        match self {
            Of::Tail => true,
            Of::Head | Of::Event(_) | Of::Foot | Of::Document(_) => false,
        }
    }
}

/// Ordered as declared, so `Only` is the first place in a block, which [`TextAt::first_of`] counts on.
///
/// What a call nests is placed by the order it's drawn in, since that work can nest another subagent's, whose events
/// fall between that work's events in the log. A text is kept by what it's known by, so its place only orders it and
/// says it's shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Among {
    Only,
    /// What went wrong, under its line, and what a subagent was asked.
    Before(Part),
    /// Counted as `Texts::draw` draws them for a text at [`Place::NextNested`]. One that isn't drawn has no place.
    Nested(usize),
    /// Such as a subagent's report, in the order of their parts.
    After(Part),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    At(TextAt),
    NextNested { seq: Seq, block: usize },
}

impl From<TextAt> for Place {
    fn from(at: TextAt) -> Self {
        Place::At(at)
    }
}
