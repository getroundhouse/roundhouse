/// Its places are bytes of the text as it was given, Markdown and all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextId(pub u64);

#[derive(Debug)]
pub enum Update {
    /// A phrase's last sample has gone to the speakers, a moment before it's heard.
    Heard { text: TextId, through: usize },
    /// The text is all heard. Comes after its last [`Update::Heard`].
    Finished { text: TextId },
    /// Reading stopped, as asked or after a failure: `cut` is the text being read and how far it had been heard, if one
    /// had started, and `never_started` the texts after it, in order. The rest of those is dropped as it comes, but a
    /// text first given after the stop is read, so a caller that wants nothing more read stops again.
    Stopped { cut: Option<(TextId, usize)>, never_started: Vec<TextId> },
    /// A phrase the voice couldn't say, or a speed it couldn't change to, is passed over, and reading goes on.
    /// Otherwise what was being read stops, and a [`Update::Stopped`] follows.
    Failed(SpeakingError),
}

#[derive(Debug, thiserror::Error)]
pub enum SpeakingError {
    #[error("the voice couldn't load: {0}")]
    Load(phonon::PhononError),
    #[error("the voice couldn't say a phrase: {0}")]
    Phrase(phonon::PhononError),
    #[error("the voice couldn't change its speed: {0}")]
    Speed(phonon::PhononError),
    #[error(transparent)]
    Speakers(#[from] sound::SpeakersError),
}
