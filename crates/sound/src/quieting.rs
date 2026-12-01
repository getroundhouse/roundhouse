use super::media::{PAUSES_MEDIA, PausedMedia, media_restored, pause_media};
use super::muting::{MUTES_OUTPUT, MutedOutput, mute_output, output_restored};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quieting {
    /// Mutes the system's sound output, which silences everything but an output whose volume only the device sets,
    /// such as many displays' speakers.
    MuteOutput,
    /// Pauses what the app the keyboard's media keys control plays, and plays it again after, if it's still that app
    /// and still paused.
    PauseMedia,
}

pub struct Quieted {
    how: Quieting,
    _until_dropped: Undone,
}

enum Undone {
    Output { _until_dropped: MutedOutput },
    Media { _until_dropped: PausedMedia },
}

impl Quieting {
    pub const ALL: [Self; 2] = [Self::MuteOutput, Self::PauseMedia];

    pub const fn is_possible(self) -> bool {
        match self {
            Self::MuteOutput => MUTES_OUTPUT,
            Self::PauseMedia => PAUSES_MEDIA,
        }
    }

    /// Doesn't wait for it. `None` where the thread that would couldn't start.
    pub fn quiet(self) -> Option<Quieted> {
        let undone = match self {
            Self::MuteOutput => Undone::Output { _until_dropped: mute_output()? },
            Self::PauseMedia => Undone::Media { _until_dropped: pause_media()? },
        };
        Some(Quieted { how: self, _until_dropped: undone })
    }
}

impl Quieted {
    pub fn how(&self) -> Quieting {
        self.how
    }
}

/// Waits until the output and media quieted have been put back. The app waits for it as it quits, since the threads
/// that put things back end with the app. What's let go of after this is called isn't waited for.
pub fn restored() -> impl Future<Output = ()> + Send + 'static {
    let waits = [output_restored(), media_restored()];
    async move {
        for wait in waits {
            let _ = wait.recv_async().await;
        }
    }
}
