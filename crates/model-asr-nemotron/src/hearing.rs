use crate::{Hints, Language, Samples};

/// A model that turns speech into text. It's loaded, used and dropped on the thread `dictation::Dictation` keeps for
/// it, so it needn't be `Send`: Core ML's models aren't.
pub trait Engine {
    /// The longest audio [`Engine::transcribe`] takes. A recording is cut into pieces no longer than this, and a
    /// sentence that would be longer is heard whole in parts.
    fn longest_piece(&self) -> Samples;

    /// Starts hearing a recording from its start, for its live text.
    fn listen(&self, hints: &Hints, language: Language) -> Box<dyn Listening + '_>;

    /// At [`crate::SAMPLE_RATE`]: a sentence's pieces, or as many as fit, no longer than [`Engine::longest_piece`].
    /// Empty when nothing was said in it.
    fn transcribe(&self, piece: &[f32], hints: &Hints, language: Language) -> Result<String, EngineError>;
}

pub trait Listening {
    /// At [`crate::SAMPLE_RATE`]. It can hold text back until it has heard what follows, but gives it in the order it
    /// was said, so a mark between two words, such as a sentence's `.`, comes before the word after it.
    fn hear(&mut self, audio: &[f32]) -> Result<Vec<Heard>, EngineError>;

    /// What was held back.
    fn finish(&mut self) -> Result<Vec<Heard>, EngineError>;

    /// No text said before this is still to come.
    fn heard_through(&self) -> Samples;
}

/// With where it was said, so it can be put in the piece it belongs to however late it comes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heard {
    /// As it joins what came before it, such as `" Tokio"` for a new word or `"ing"` for the end of one.
    pub text: String,
    pub at: Samples,
}

/// In words for the person.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct EngineError(pub String);
