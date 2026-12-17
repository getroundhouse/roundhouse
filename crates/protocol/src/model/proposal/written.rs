use serde::{Deserialize, Serialize};

/// A structure rather than one document, so a client can draw an outline, each option as a card, and a choice for each
/// question. Nothing is checked as it's read: [`Proposed::check`] says whether one can be made.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Proposed {
    #[n(1)]
    pub title: String,
    /// Markdown, before the first question.
    #[serde(default)]
    #[n(2)]
    pub context: String,
    #[n(3)]
    pub questions: Vec<ProposalQuestion>,
}

impl Proposed {
    /// Each part of its Markdown, in the order it's read.
    pub fn markdown(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.context.as_str()).chain(self.questions.iter().flat_map(ProposalQuestion::markdown))
    }
}

impl ProposalQuestion {
    fn markdown(&self) -> impl Iterator<Item = &str> {
        let bodies = self.options.iter().map(|option| option.body.as_str());
        let why = self.recommended.iter().map(|recommended| recommended.why.as_str());
        std::iter::once(self.details.as_str()).chain(bodies).chain(why)
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProposalQuestion {
    #[n(1)]
    pub header: String,
    #[n(2)]
    pub text: String,
    /// Markdown between the question and the options.
    #[serde(default)]
    #[n(3)]
    pub details: String,
    #[n(4)]
    pub options: Vec<ProposalOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub recommended: Option<Recommendation>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProposalOption {
    #[n(1)]
    pub label: String,
    /// One line, under the label.
    #[serde(default)]
    #[n(2)]
    pub description: String,
    /// Markdown: the option in full.
    #[serde(default)]
    #[n(3)]
    pub body: String,
    /// Given to keep an option's letter when one before it was dropped. `None` takes the first letter no other option
    /// has. An older worker reads each option by its place instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub letter: Option<OptionLetter>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Recommendation {
    #[n(1)]
    pub option: OptionPlace,
    /// Markdown.
    #[serde(default)]
    #[n(2)]
    pub why: String,
}

/// From 0. The person and the agent name an option by its letter instead.
#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct OptionPlace(pub u8);

impl OptionPlace {
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "String", into = "String")]
pub struct OptionLetter(#[cbor(decode_with = "letter")] char);

fn letter<C>(decoder: &mut rrpc::minicbor::Decoder<'_>, _: &mut C) -> Result<char, rrpc::minicbor::decode::Error> {
    OptionLetter::uppercase(decoder.char()?)
        .map(|letter| letter.0)
        .ok_or_else(|| rrpc::minicbor::decode::Error::message("expected an option letter from A to Z"))
}

impl TryFrom<String> for OptionLetter {
    type Error = String;

    fn try_from(written: String) -> Result<Self, Self::Error> {
        Self::read(&written).ok_or_else(|| format!("{written:?} isn't a letter from A to Z"))
    }
}

impl From<OptionLetter> for String {
    fn from(letter: OptionLetter) -> Self {
        letter.to_string()
    }
}

impl OptionLetter {
    pub fn read(written: &str) -> Option<Self> {
        let mut chars = written.trim().chars();
        let (Some(only), None) = (chars.next(), chars.next()) else { return None };
        Self::uppercase(only.to_ascii_uppercase())
    }

    fn uppercase(c: char) -> Option<Self> {
        c.is_ascii_uppercase().then_some(Self(c))
    }

    fn all() -> impl Iterator<Item = Self> {
        ('A'..='Z').map(Self)
    }
}

impl std::fmt::Display for OptionLetter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl ProposalQuestion {
    /// The one the agent gave it, or else the first that no option was given and no option before it takes, so options
    /// given none are A, B, C in order.
    pub fn letter(&self, place: OptionPlace) -> Option<OptionLetter> {
        self.letters().nth(place.index())
    }

    fn letters(&self) -> impl Iterator<Item = OptionLetter> + '_ {
        let given: Vec<OptionLetter> = self.options.iter().filter_map(|option| option.letter).collect();
        let mut free = OptionLetter::all().filter(move |letter| !given.contains(letter));
        // Past Z, which no question gets near, an option takes Z again, which the check refuses.
        self.options.iter().map(move |option| option.letter.or_else(|| free.next()).unwrap_or(OptionLetter('Z')))
    }

    pub(super) fn letter_twice(&self) -> Option<OptionLetter> {
        let letters: Vec<OptionLetter> = self.letters().collect();
        letters.iter().enumerate().find(|(at, letter)| letters[..*at].contains(letter)).map(|(_, letter)| *letter)
    }

    pub fn place_of(&self, letter: OptionLetter) -> Option<OptionPlace> {
        self.places().find(|place| self.letter(*place) == Some(letter))
    }

    pub fn named(&self, place: OptionPlace) -> Option<(OptionLetter, &ProposalOption)> {
        Some((self.letter(place)?, self.options.get(place.index())?))
    }

    pub fn places(&self) -> impl Iterator<Item = OptionPlace> + use<> {
        let count = u8::try_from(self.options.len()).unwrap_or(u8::MAX);
        (0..count).map(OptionPlace)
    }
}
