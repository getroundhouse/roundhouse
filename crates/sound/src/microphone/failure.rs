#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MicrophoneError {
    #[error("the app isn't allowed to use the microphone")]
    Denied,
    #[error("the app hasn't asked to use the microphone")]
    NotAsked,
    #[error("there's no microphone")]
    Missing,
    #[error("{0} is disconnected")]
    Disconnected(String),
    /// On an iPhone or an iPad, this ends what was heard with it.
    #[error("the microphone was taken for something else, such as a call")]
    Interrupted,
    #[error("the microphone stopped working: {0}")]
    Failed(String),
}
