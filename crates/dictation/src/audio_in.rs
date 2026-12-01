#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioIn {
    /// What the microphone hears from when the recording starts until it's stopped, where [`sound::HEARS`] says it's
    /// heard.
    Microphone,
    /// Only what a test gives the recording with [`crate::Recording::feed`], since a test has no microphone, and no
    /// system can be relied on to have one a program can play into.
    #[cfg(any(test, feature = "testing"))]
    Fed,
}
