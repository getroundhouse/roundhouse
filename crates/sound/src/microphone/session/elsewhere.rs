//! A Mac, Windows and Linux record from the input device an app chooses beside any other app, so there's no session to
//! share.

use crate::microphone::MicrophoneError;

pub(in crate::microphone) struct Session;

impl Session {
    #[expect(clippy::unnecessary_wraps, reason = "like the iPhone's start, which fails if the system won't record")]
    pub(in crate::microphone) fn start(_taken: impl Fn() + Send + Sync + 'static) -> Result<Self, MicrophoneError> {
        Ok(Self)
    }
}
