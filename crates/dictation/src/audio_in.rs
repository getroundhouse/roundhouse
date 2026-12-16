#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioIn {
    /// What the microphone hears from when the recording starts until it's stopped.
    /// With no choice, follow the system default at the start of each recording.
    Microphone(Option<sound::MicrophoneChoice>),
    /// Only what a test gives the recording with [`crate::Recording::feed`], since a test has no microphone, and no
    /// system can be relied on to have one a program can play into.
    #[cfg(any(test, feature = "testing"))]
    Fed,
    /// The same test audio, with the result of opening a named microphone before any speech.
    #[cfg(any(test, feature = "testing"))]
    FedFrom(Result<sound::InputDevice, sound::MicrophoneError>),
}
