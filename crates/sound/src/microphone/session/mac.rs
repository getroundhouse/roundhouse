//! A Mac, where an app records from the input device it chooses beside any other app, so there's no session to share,
//! and nothing takes the microphone away.

use crate::microphone::MicrophoneError;

/// Nothing to hold.
pub(in crate::microphone) struct Session;

impl Session {
    /// Has nothing to start, and never calls `taken`.
    #[expect(clippy::unnecessary_wraps, reason = "in the place of an iPhone's, which fails if the system won't record")]
    pub(in crate::microphone) fn start(_taken: impl Fn() + Send + Sync + 'static) -> Result<Self, MicrophoneError> {
        Ok(Self)
    }
}
