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
    /// The microphone opened.
    Opened,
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
        let mut logged = Logged::start(place, about.hints.words().len(), recording.diagnostics());
        let keep = taken.map(|taken| {
            let (id, said) = logged.keep();
            Box::new(Keeping { id, place, about, taken, said })
        });
        for how in Quieting::ALL.into_iter().filter(|how| source::quiets(*how, cx)) {
            recording.quiet(how);
        }
        if let Some(kept) = keep {
            source::keep(*kept, cx);
        }
        (Self { recording, live: String::new(), stopping: false, logged }, updates)
    }

    pub(crate) fn heard(&mut self, first: Update, more: &flume::Receiver<Update>) -> Option<Heard> {
        match latest(first, more, &self.logged) {
            Update::Opened(device) => {
                self.logged.opened(&device);
                Some(Heard::Opened)
            }
            Update::Transcript { final_text, live } => {
                self.live = live;
                self.logged.diagnostics.applied();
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

    pub(crate) fn backgrounded(&self) {
        let _active = self.logged.diagnostics.enter();
        tracing::info!(name: "dictation.backgrounded", "The app went into the background while dictating");
    }

    pub(crate) fn cancelled(&mut self) {
        self.logged.cancelled();
    }

    pub(crate) fn inserted_in_field(&self) {
        self.logged.diagnostics.inserted();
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
            format!("Dictation stopped: {name} was disconnected. Dictating again uses the system's microphone.")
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
    use std::time::Duration;

    use dictation::fake::FakeEngine;
    use dictation::{AudioIn, Dictation, Ending, Hints, Language, Update};
    use telemetry_sdk::testing::Logs;

    use super::{Logged, Place, latest};
    use crate::Said;

    fn transcript(sentence: Option<&str>, live: &str) -> Update {
        Update::Transcript { final_text: sentence.map(str::to_owned), live: live.to_owned() }
    }

    #[test]
    fn a_slow_field_skips_old_previews_and_keeps_each_insertion_with_its_remaining_words() {
        let (send, updates) = flume::unbounded();
        let mut logged = Logged::start(Place::Composer, 0, dictation::Diagnostics::default());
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
        let logged = Logged::start(Place::Composer, 0, dictation::Diagnostics::default());
        send.send(transcript(None, "fix the")).unwrap();
        send.send(transcript(None, "fix the test")).unwrap();

        assert_eq!(latest(transcript(None, "fix"), &updates, &logged), transcript(None, "fix the test"));
    }

    #[test]
    fn the_field_counts_progress_without_logging_the_words_even_without_a_trace_provider() {
        let logs = Logs::capture();
        let engine = FakeEngine::new(&["secret", "quokka"]).hearing_nothing_whole();
        let audio = engine.saying("secret quokka");
        let worker = Dictation::start(move || Ok(Box::new(engine.clone())), Duration::from_secs(60)).unwrap();
        let hints = Hints::new(["WombatService"]);
        let (recording, updates) = worker.record_with_diagnostics(AudioIn::Fed, hints, Language::Auto, None);
        let logged = Logged::start(Place::Composer, 1, recording.diagnostics());
        let mut field = super::Dictating { recording, logged, live: String::new(), stopping: false };
        field.recording.feed(audio);
        field.stop();
        loop {
            match updates.recv_timeout(waiting::LIMIT) {
                Ok(update) => {
                    if let Some(super::Heard::Final(_)) = field.heard(update, &updates) {
                        field.inserted_in_field();
                    }
                }
                Err(flume::RecvTimeoutError::Disconnected) => break,
                Err(flume::RecvTimeoutError::Timeout) => panic!("timed out waiting for dictation update"),
            }
        }
        drop(field);

        let events = logs.events();
        assert!(events.iter().all(|event| event.get("trace_id").is_none()));
        let last = events.iter().find(|e| e["event"] == "dictation.progress" && e["fields"]["last"] == true).unwrap();
        let counts = &last["fields"];
        assert_eq!(counts["audio_ms"], counts["processed_ms"]);
        assert_eq!(counts["backlog_ms"], 0);
        assert!(counts["peak_percent"].as_u64().unwrap() > 0);
        assert_eq!(counts["updates"], counts["received"]);
        assert!(counts["applied"].as_u64().unwrap() > 0);
        assert_eq!(counts["inserted"], 1);
        assert_eq!(counts["empty_results"], 1);
        assert_eq!(events.last().unwrap()["fields"]["how"], "heard");

        let text = logs.text().to_lowercase();
        for private in ["quokka", "secret", "wombat"] {
            assert!(!text.contains(private), "{text}");
        }
    }
}
