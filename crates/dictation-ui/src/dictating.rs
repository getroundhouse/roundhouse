use dictation::{DictationError, Ending, Recording, Update};
use gpui_kit::App;
use look::Reach;
use sound::{MicrophoneError, Permission, Quieting};

use crate::logged::{self, Logged};
use crate::source::{self, Recorded};
use crate::{InsertedBy, Keeping, Place};

pub const NOTHING_HEARD: &str = "No speech was heard.";

/// What to do about a microphone the system doesn't let the app use, on the device `reach` is.
pub fn allow_the_microphone(reach: Reach) -> &'static str {
    match reach {
        Reach::Desk => ALLOW_ON_A_COMPUTER,
        Reach::Handheld => "Allow Roundhouse to use the microphone in Settings, then try again.",
    }
}

/// Where this computer's system lets an app use the microphone. Linux has no such setting, and refuses only a person
/// who may not use the sound device.
const ALLOW_ON_A_COMPUTER: &str = if cfg!(target_os = "macos") {
    "Allow Roundhouse to use the microphone in System Settings › Privacy & Security › Microphone, then try again."
} else if cfg!(windows) {
    "Turn on Microphone access and Let desktop apps access your microphone, in Settings › Privacy & security › \
     Microphone, then try again."
} else {
    "The system didn't let Roundhouse open the microphone. Let your user use the sound device, then try again."
};

/// Dropping it cancels the recording, which puts back what it quieted.
pub(crate) struct Dictating {
    pub(crate) recording: Recording,
    pub(crate) live: String,
    pub(crate) stopping: bool,
    logged: Logged,
}

pub(crate) enum Heard {
    Final(String),
    Nothing,
    Failed(String),
}

pub(crate) enum Refused {
    Asking,
    Denied(String),
}

/// The microphone is allowed, or isn't what it hears. The first time, has the system ask the person.
pub(crate) fn may_start(place: Place, reach: Reach, cx: &App) -> Result<(), Refused> {
    if !source::uses_microphone(cx) {
        return Ok(());
    }
    match sound::microphone_permission() {
        Permission::Allowed => Ok(()),
        Permission::NotAsked => {
            sound::ask_for_microphone(|_| {});
            Err(Refused::Asking)
        }
        Permission::Denied => {
            logged::microphone_denied(place);
            Err(Refused::Denied(allow_the_microphone(reach).to_string()))
        }
    }
}

impl Dictating {
    pub(crate) fn begin(recorded: Recorded, place: Place, cx: &mut App) -> (Self, flume::Receiver<Update>) {
        let Recorded { listening: source::Listening { recording, updates, taken }, about } = recorded;
        let mut logged = Logged::start(place, about.hints.words().len());
        if let Some(taken) = taken {
            let (id, said) = logged.keep();
            source::keep(Keeping { id, place, about, taken, said }, cx);
        }
        // Only now, rather than as it starts to listen, so a press let go of before it dictates doesn't cut what's
        // playing.
        for how in Quieting::ALL.into_iter().filter(|how| source::quiets(*how, cx)) {
            recording.quiet(how);
        }
        (Self { recording, live: String::new(), stopping: false, logged }, updates)
    }

    pub(crate) fn heard(&mut self, update: Update, reach: Reach) -> Option<Heard> {
        match update {
            Update::Opened(device) => self.logged.opened(&device),
            Update::Hearing(text) => {
                self.logged.live(&text);
                self.live = text;
            }
            Update::Final(text) => {
                self.logged.final_text(&text);
                return Some(Heard::Final(text));
            }
            Update::Ended(ending) => {
                self.logged.ended(ending);
                return (ending == Ending::NothingHeard).then_some(Heard::Nothing);
            }
            Update::Failed(error) => {
                self.logged.failed(&error);
                return Some(Heard::Failed(failure(&error, reach)));
            }
        }
        None
    }

    /// Keeps what was heard for the last words. Returns whether it stopped now, rather than already.
    pub(crate) fn stop(&mut self) -> bool {
        if self.stopping {
            return false;
        }
        self.stopping = true;
        self.recording.stop();
        self.logged.stopped();
        true
    }

    pub(crate) fn cancelled(&mut self) {
        self.logged.cancelled();
    }

    pub(crate) fn inserted(&self, text: &str, by: InsertedBy) {
        self.logged.inserted(text, by);
    }
}

fn failure(error: &DictationError, reach: Reach) -> String {
    match error {
        DictationError::Microphone(MicrophoneError::Denied) => allow_the_microphone(reach).to_string(),
        DictationError::Microphone(MicrophoneError::NotAsked) => {
            "Dictate again, and allow Roundhouse to use the microphone when asked.".to_string()
        }
        DictationError::Microphone(MicrophoneError::Missing) => "There's no microphone to dictate with.".to_string(),
        DictationError::Microphone(MicrophoneError::Failed(_) | MicrophoneError::Interrupted)
        | DictationError::Engine(_)
        | DictationError::AudioBacklog => {
            format!("Dictation stopped: {error}.")
        }
    }
}
