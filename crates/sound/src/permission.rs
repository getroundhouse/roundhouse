#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Allowed,
    /// Refused, or not theirs to allow, such as on a Mac a profile manages. Only the system's settings change it.
    Denied,
    /// For the microphone, [`crate::ask_for_microphone`] has the system ask.
    NotAsked,
}
