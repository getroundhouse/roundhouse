use crate::{Hints, Language, Samples};

/// The engine stays on the thread that loaded it. Only a session's finalizer goes to another thread.
pub trait Engine {
    /// The longest audio the finalizer takes. A sentence that would be longer is heard whole in parts.
    fn longest_piece(&self) -> Samples;

    fn session(&self, hints: &Hints, language: Language) -> Session<'_>;
}

/// Both passes hear one recording in the same language and with the same hints.
pub struct Session<'e> {
    pub live: Box<dyn Listening + 'e>,
    pub finalizer: Finalizer<'e>,
}

/// Hears one sentence at a time, at [`crate::SAMPLE_RATE`], while the live pass hears what follows it.
pub type Finalizer<'e> = Box<dyn FnMut(&[f32]) -> Result<String, EngineError> + Send + 'e>;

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
