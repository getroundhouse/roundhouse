use clap::ValueEnum;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, ValueEnum, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Set {
    /// Tech-Sentences' test split: one speaker's dictation, dense in developer terms.
    TechSentences,
    /// `LibriSpeech`'s test-clean, read from books by many voices, with Le et al.'s lists of 100 words.
    Librispeech,
    /// Tech-Sentences' training split, where an everyday word is said and a technical one that sounds like it, such
    /// as `crate` for "create", is hinted.
    SoundAlikes,
    /// The same, where what's hinted is the word said with a capital, a product's name, such as `Signal` for "signal".
    Capitals,
}

impl Set {
    pub(crate) const ALL: [Self; 4] = [Self::TechSentences, Self::Librispeech, Self::SoundAlikes, Self::Capitals];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::TechSentences => "tech-sentences",
            Self::Librispeech => "librispeech",
            Self::SoundAlikes => "sound-alikes",
            Self::Capitals => "capitals",
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|set| set.name() == name)
    }

    /// Whether the set's texts have capitals, so a term is spelled right only with its own capitals. `LibriSpeech`'s is
    /// all lower case.
    pub(crate) fn is_cased(self) -> bool {
        !matches!(self, Self::Librispeech)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Condition {
    NoHints,
    /// Only the terms said, and for a sound-alike, the word it sounds like.
    Said,
    /// Those among unrelated words, as a field gets them.
    AmongOthers,
}

impl Condition {
    /// The order a clip is heard in: first among others, as a field gives words, and then with fewer. The engine
    /// remembers the first hearing's encodings for the others, so only its times are what a person would wait.
    pub(crate) const HEARD: [Self; 3] = [Self::AmongOthers, Self::Said, Self::NoHints];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::NoHints => "no-hints",
            Self::Said => "said",
            Self::AmongOthers => "among-others",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Clip {
    pub(crate) set: Set,
    /// Its dataset's own name for it.
    pub(crate) id: String,
    /// As it should be written.
    pub(crate) text: String,
    /// The terms in it a person would want spelled right, hinted but for [`Condition::NoHints`].
    pub(crate) terms: Vec<String>,
    /// Words that sound like something said and aren't, hinted with the terms: the sound-alikes'.
    pub(crate) sound_alikes: Vec<String>,
    /// Words that aren't said, hinted only [`Condition::AmongOthers`].
    pub(crate) unrelated: Vec<String>,
    pub(crate) audio: Source,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Source {
    /// Bytes of a file at a URL, which are a whole FLAC or WAV file.
    Range { url: String, start: u64, length: u64 },
    /// By its path in the eval's cache.
    Cached(String),
    /// Already at the model's rate, for a test.
    Samples(Vec<f32>),
}

impl Clip {
    /// The terms, then what sounds like them, then the unrelated words.
    pub(crate) fn hint_words(&self, condition: Condition) -> Vec<String> {
        let unrelated: &[String] = if condition == Condition::AmongOthers { &self.unrelated } else { &[] };
        match condition {
            Condition::NoHints => Vec::new(),
            Condition::Said | Condition::AmongOthers => {
                self.terms.iter().chain(&self.sound_alikes).chain(unrelated).cloned().collect()
            }
        }
    }

    pub(crate) fn unsaid(&self) -> impl Iterator<Item = &str> {
        self.sound_alikes.iter().chain(&self.unrelated).map(String::as_str)
    }

    /// Its set's name, then its ID.
    pub(crate) fn key(&self) -> String {
        format!("{}/{}", self.set.name(), self.id)
    }
}
