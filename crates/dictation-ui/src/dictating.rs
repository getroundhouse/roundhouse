//! A recording once it has begun to dictate, whatever it's dictated into: what's said of it to the log and to what
//! keeps it, how it quiets what's playing, and what each update means to the host that shows it. The host keeps where
//! the words go and how they're drawn.

use dictation::{DictationError, Ending, Recording, Update};
use gpui_kit::App;
use sound::{MicrophoneError, Permission, Quieting};

use crate::logged::{self, Logged};
use crate::source::{self, Recorded};
use crate::{InsertedBy, Keeping, Place};

pub const NOTHING_HEARD: &str = "No speech was heard.";

/// What to do once the person has said the app may not use the microphone: where to allow it, in a Mac's System
/// Settings, or on a handheld, its Settings, which the host can open at the app's own page.
pub fn allow_the_microphone() -> &'static str {
    match look::Reach::now() {
        look::Reach::Desk => {
            "Allow Roundhouse to use the microphone in System Settings › Privacy & Security › Microphone, then try again."
        }
        look::Reach::Handheld => "Allow Roundhouse to use the microphone in Settings, then try again.",
    }
}

/// A recording that has begun to dictate. Dropping it cancels the recording, which puts back what it quieted.
pub(crate) struct Dictating {
    pub(crate) recording: Recording,
    /// What's heard and not final yet.
    pub(crate) live: String,
    /// Whether it has been stopped, and its last words are still to come.
    pub(crate) stopping: bool,
    logged: Logged,
}

/// What an update asks of the host, beyond drawing [`Dictating::live`] again.
pub(crate) enum Heard {
    /// A sentence's final text, to put in.
    Final(String),
    /// It ended, having heard nothing.
    Nothing,
    /// It failed, with why, in words for the person.
    Failed(String),
}

/// Why a recording can't start yet.
pub(crate) enum Refused {
    /// The system is asking the person whether the app may use the microphone.
    Asking,
    /// The person said it may not, with what to do about it, in words for them.
    Denied(String),
}

/// Whether a recording for the field at `place` may start: the microphone is allowed, or isn't what it hears. The first
/// time, has the system ask the person.
pub(crate) fn may_start(place: Place, cx: &App) -> Result<(), Refused> {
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
            Err(Refused::Denied(allow_the_microphone().to_string()))
        }
    }
}

impl Dictating {
    /// Begins to dictate `recorded` into the field at `place`: says so to the log, keeps it if the person chose to,
    /// and quiets what's playing as they chose. Gives the updates the host hears it by.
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

    /// Hears `update`, and says what it asks of the host.
    pub(crate) fn heard(&mut self, update: Update) -> Option<Heard> {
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
                return Some(Heard::Failed(failure(&error)));
            }
        }
        None
    }

    /// Stops hearing, keeping what was heard for the last words, unless it's stopping already. Returns whether it
    /// stopped now.
    pub(crate) fn stop(&mut self) -> bool {
        if self.stopping {
            return false;
        }
        self.stopping = true;
        self.recording.stop();
        self.logged.stopped();
        true
    }

    /// The person cancelled it, which is how it ends once it's dropped.
    pub(crate) fn cancelled(&mut self) {
        self.logged.cancelled();
    }

    /// What was heard of it went into another app's field, `by` the way that took it.
    pub(crate) fn inserted(&self, text: &str, by: InsertedBy) {
        self.logged.inserted(text, by);
    }
}

fn failure(error: &DictationError) -> String {
    match error {
        DictationError::Microphone(MicrophoneError::Denied) => allow_the_microphone().to_string(),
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
