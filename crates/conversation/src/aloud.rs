//! A text read out on its own, apart from any conversation, as a turn's final message is when its Read aloud button is
//! pressed. One is read at a time, and the hub isn't told, since nothing in the chat changes.

use client_core::conversation::Readiness;
use speaking::{Speaking, SpeakingError, TextId, Update};

use crate::Voices;

/// `K` says which text is being read, such as the turn it ended.
pub struct Aloud<K> {
    /// Started the first time something's read, so the voice loads only once it's wanted. It's a voice apart from a
    /// conversation's, so one never waits on the other.
    speaking: Option<Speaking>,
    reading: Option<(TextId, K)>,
    next: u64,
}

impl<K> Default for Aloud<K> {
    fn default() -> Self {
        Self { speaking: None, reading: None, next: 0 }
    }
}

impl<K: PartialEq> Aloud<K> {
    /// Stops what's being read, and reads `text` instead. Reads nothing, and says so, until `voices` are ready, or
    /// when its voice couldn't start.
    pub fn read(&mut self, voices: &Voices, key: K, text: &str) -> bool {
        if voices.ready() != Readiness::Ready {
            return false;
        }
        self.stop();
        if self.speaking.is_none() && !voices.is_silent() {
            let Ok(speaking) = voices.speaking() else { return false };
            self.speaking = Some(speaking);
        }
        let id = TextId(self.next);
        self.next += 1;
        if let Some(speaking) = &self.speaking {
            speaking.set_speed(voices.speed());
            speaking.say(id, 0, text);
            speaking.end(id);
        }
        self.reading = Some((id, key));
        true
    }

    /// The voice stops at once, so it reads nothing more, whatever it says after.
    pub fn stop(&mut self) {
        if self.reading.take().is_some()
            && let Some(speaking) = &self.speaking
        {
            speaking.stop();
        }
    }

    pub fn reading(&self) -> Option<&K> {
        self.reading.as_ref().map(|(_, key)| key)
    }

    /// What the voice says as it reads, for [`Self::heard`]. `None` until something's been read.
    pub fn updates(&self) -> Option<flume::Receiver<Update>> {
        self.speaking.as_ref().map(Speaking::updates)
    }

    /// Takes in what the voice said, and gives back whether what's being read changed, as when it's read to the end.
    pub fn heard(&mut self, voices: &Voices, update: Update) -> bool {
        let ended = match update {
            Update::Finished { text } => Some(text),
            Update::Stopped { cut, never_started } => {
                let now = self.reading.as_ref().map(|(id, _)| *id);
                cut.map(|(text, _)| text).into_iter().chain(never_started).find(|text| Some(*text) == now)
            }
            // A Stopped follows.
            Update::Failed(SpeakingError::Load(e)) => {
                voices.couldnt_load(&e);
                None
            }
            Update::Heard { .. }
            | Update::Failed(SpeakingError::Phrase(_) | SpeakingError::Speakers(_) | SpeakingError::Speed(_)) => None,
        };
        // Only the text being read, since one stopped to read another says so after the other has started.
        let ends = ended.is_some_and(|text| self.reading.as_ref().is_some_and(|(id, _)| *id == text));
        if ends {
            self.reading = None;
        }
        ends
    }
}

#[cfg(test)]
mod tests {
    use speaking::{TextId, Update};

    use super::Aloud;
    use crate::Voices;

    fn reading(text: &str) -> (Aloud<&'static str>, Voices) {
        let voices = Voices::silent();
        voices.turn_on();
        let mut aloud = Aloud::default();
        assert!(aloud.read(&voices, "first", text));
        (aloud, voices)
    }

    #[test]
    fn nothing_is_read_until_the_voice_is_ready() {
        let mut aloud = Aloud::default();
        assert!(!aloud.read(&Voices::silent(), "turn", "Done."), "speech isn't on");
        assert_eq!(aloud.reading(), None);
    }

    #[test]
    fn a_text_read_to_its_end_is_no_longer_being_read() {
        let (mut aloud, voices) = reading("Done.");
        assert_eq!(aloud.reading(), Some(&"first"));
        assert!(!aloud.heard(&voices, Update::Heard { text: TextId(0), through: 5 }));
        assert!(aloud.heard(&voices, Update::Finished { text: TextId(0) }));
        assert_eq!(aloud.reading(), None);
    }

    #[test]
    fn reading_another_stops_the_first_and_what_the_voice_says_of_the_first_changes_nothing() {
        let (mut aloud, voices) = reading("Done.");
        assert!(aloud.read(&voices, "second", "Also done."));
        assert_eq!(aloud.reading(), Some(&"second"));

        let first_cut = Update::Stopped { cut: Some((TextId(0), 2)), never_started: Vec::new() };
        assert!(!aloud.heard(&voices, first_cut));
        assert!(!aloud.heard(&voices, Update::Finished { text: TextId(0) }));
        assert_eq!(aloud.reading(), Some(&"second"));

        let second_cut = Update::Stopped { cut: None, never_started: vec![TextId(1)] };
        assert!(aloud.heard(&voices, second_cut), "stopped before it started");
        assert_eq!(aloud.reading(), None);
    }

    #[test]
    fn stopping_reads_nothing_more() {
        let (mut aloud, voices) = reading("Done.");
        aloud.stop();
        assert_eq!(aloud.reading(), None);
        assert!(!aloud.heard(&voices, Update::Finished { text: TextId(0) }), "already stopped");
    }
}
