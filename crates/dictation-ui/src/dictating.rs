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
    quiet: Vec<Quieting>,
    keep: Option<Box<Keeping>>,
}

pub(crate) enum Heard {
    /// The microphone opened, with what to keep of the recording if it waited for that.
    Opened(Option<Box<Keeping>>),
    Final(String),
    Nothing,
    Failed(DictationError),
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
        let keep = taken.map(|taken| {
            let (id, said) = logged.keep();
            Box::new(Keeping { id, place, about, taken, said })
        });
        let quiet = Quieting::ALL.into_iter().filter(|how| source::quiets(*how, cx)).collect();
        let mut this = Self { recording, live: String::new(), stopping: false, logged, quiet, keep };
        // A missing choice must neither interrupt playback nor leave an empty saved recording.
        if !this.recording.has_chosen_microphone()
            && let Some(kept) = this.opened()
        {
            source::keep(*kept, cx);
        }
        (this, updates)
    }

    fn opened(&mut self) -> Option<Box<Keeping>> {
        for how in self.quiet.drain(..) {
            self.recording.quiet(how);
        }
        self.keep.take()
    }

    pub(crate) fn heard(&mut self, first: Update, more: &flume::Receiver<Update>) -> Option<Heard> {
        match latest(first, more, &self.logged) {
            Update::Opened(device) => {
                self.logged.opened(&device);
                Some(Heard::Opened(self.opened()))
            }
            Update::Transcript { final_text, live } => {
                self.live = live;
                final_text.map(Heard::Final)
            }
            Update::Ended(ending) => {
                self.logged.ended(ending);
                (ending == Ending::NothingHeard).then_some(Heard::Nothing)
            }
            Update::Failed(error) => {
                self.logged.failed(&error);
                Some(Heard::Failed(error))
            }
        }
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

pub(crate) fn failure(error: &DictationError, reach: Reach) -> String {
    match error {
        DictationError::Microphone(MicrophoneError::Denied) => allow_the_microphone(reach).to_string(),
        DictationError::Microphone(MicrophoneError::NotAsked) => {
            "Dictate again, and allow Roundhouse to use the microphone when asked.".to_string()
        }
        DictationError::Microphone(MicrophoneError::Disconnected(name)) => {
            format!("{name} is disconnected. Reconnect it or choose another microphone in Settings › Voice.")
        }
        DictationError::Microphone(MicrophoneError::Missing) => "There's no microphone to dictate with.".to_string(),
        DictationError::Microphone(MicrophoneError::Failed(_) | MicrophoneError::Interrupted)
        | DictationError::Engine(_)
        | DictationError::AudioBacklog => {
            format!("Dictation stopped: {error}.")
        }
    }
}

/// Skip superseded previews when the main thread has fallen behind. Keep their history for saved
/// recordings and stop at the first insertion, so every sentence is inserted exactly once.
fn latest(mut update: Update, more: &flume::Receiver<Update>, logged: &Logged) -> Update {
    while let Update::Transcript { final_text, live } = &update {
        if let Some(text) = final_text {
            logged.final_text(text);
        }
        logged.live(live);
        if final_text.is_some() {
            break;
        }
        let Ok(next) = more.try_recv() else { break };
        update = next;
    }
    update
}

#[cfg(test)]
mod tests {
    use dictation::{Ending, Update};

    use super::{Logged, Place, latest};
    use crate::Said;

    fn transcript(sentence: Option<&str>, live: &str) -> Update {
        Update::Transcript { final_text: sentence.map(str::to_owned), live: live.to_owned() }
    }

    #[test]
    fn a_slow_field_skips_old_previews_and_keeps_each_insertion_with_its_remaining_words() {
        let (send, updates) = flume::unbounded();
        let mut logged = Logged::start(Place::Composer, 0);
        let (_, kept) = logged.keep();
        let first = transcript(Some("Fix it."), "run");
        let second = transcript(Some("Run it."), "");
        for update in [
            transcript(None, "fix"),
            transcript(None, "fix it. run"),
            first.clone(),
            transcript(None, "run it"),
            second.clone(),
            Update::Ended(Ending::Heard),
        ] {
            send.send(update).unwrap();
        }

        let next = || latest(updates.try_recv().unwrap(), &updates, &logged);
        assert_eq!(next(), first);
        assert_eq!(next(), second);
        assert_eq!(next(), Update::Ended(Ending::Heard));
        let history: Vec<_> = kept.try_iter().map(|(_, said)| said).collect();
        assert_eq!(
            history,
            [
                Said::Live("fix".into()),
                Said::Live("fix it. run".into()),
                Said::Final("Fix it.".into()),
                Said::Live("run".into()),
                Said::Live("run it".into()),
                Said::Final("Run it.".into()),
                Said::Live(String::new()),
            ]
        );
    }

    #[test]
    fn the_newest_preview_is_shown_without_waiting_for_an_insertion() {
        let (send, updates) = flume::unbounded();
        let logged = Logged::start(Place::Composer, 0);
        send.send(transcript(None, "fix the")).unwrap();
        send.send(transcript(None, "fix the test")).unwrap();

        assert_eq!(latest(transcript(None, "fix"), &updates, &logged), transcript(None, "fix the test"));
    }
}
