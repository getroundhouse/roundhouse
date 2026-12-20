#[derive(Clone, Debug)]
pub enum AudioIn {
    /// What the microphone hears from when the recording starts until it's stopped.
    /// With no choice, follow the system default at the start of each recording.
    Microphone(sound::MicrophoneOptions),
    /// Only what a test gives the recording with [`crate::Recording::feed`], since a test has no microphone, and no
    /// system can be relied on to have one a program can play into.
    #[cfg(any(test, feature = "testing"))]
    Fed,
    /// The same test audio, with the result of opening a named microphone before any speech, once the test sends it,
    /// as a real one can take a while to open.
    #[cfg(any(test, feature = "testing"))]
    FedFrom(flume::Receiver<Result<sound::InputDevice, sound::MicrophoneError>>),
}
