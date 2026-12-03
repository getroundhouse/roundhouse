use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;

use client_core::conversation::{FromVoice, Readiness, ToVoice, Voice, VoiceText};
use models::{Fetched, ModelFiles, Progress};
use parking_lot::Mutex;
use phonon::{MODEL, Phonon, Speed};
use speaking::{Speaking, SpeakingError, TextId, Update};

pub const FILES: ModelFiles = MODEL;

#[derive(Clone)]
pub struct Voices {
    shared: Arc<Shared>,
}

struct Shared {
    model_dir: PathBuf,
    from: String,
    here: &'static str,
    on: Mutex<bool>,
    ready: Mutex<Readiness>,
    fetching: Mutex<bool>,
    speed: Mutex<Speed>,
    silent: bool,
    tell: flume::Sender<()>,
    changed: flume::Receiver<()>,
}

impl Voices {
    /// `here` names the device as words about it do, such as "this Mac". Nothing is fetched until
    /// [`Self::turn_on`].
    pub fn new(model_dir: PathBuf, here: &'static str) -> Self {
        Self::fetched_from(model_dir, here, MODEL.hugging_face())
    }

    pub fn fetched_from(model_dir: PathBuf, here: &'static str, from: String) -> Self {
        Self::made(model_dir, here, from, false)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn silent() -> Self {
        Self::made(PathBuf::new(), "this device", String::new(), true)
    }

    fn made(model_dir: PathBuf, here: &'static str, from: String, silent: bool) -> Self {
        let (tell, changed) = flume::bounded(1);
        let (on, ready, fetching) = (Mutex::new(false), Mutex::new(Readiness::NotOn), Mutex::new(false));
        let speed = Mutex::new(Speed::default());
        Self { shared: Arc::new(Shared { model_dir, from, here, on, ready, fetching, speed, silent, tell, changed }) }
    }

    /// Turns voices on, fetching the model if it isn't here yet, or again after a fetch that failed.
    pub fn turn_on(&self) {
        *self.shared.on.lock() = true;
        if self.shared.silent || MODEL.is_here(&self.shared.model_dir) {
            self.set(Readiness::Ready);
            return;
        }
        if std::mem::replace(&mut *self.shared.fetching.lock(), true) {
            let _ = self.shared.tell.try_send(());
            return;
        }
        self.set(Readiness::Downloading(None));
        let voices = self.clone();
        let fetch = move || {
            let ready = match voices.fetch() {
                Ok(()) => Readiness::Ready,
                Err(why) => Readiness::Failed(why),
            };
            *voices.shared.fetching.lock() = false;
            voices.set(ready);
        };
        if let Err(e) = std::thread::Builder::new().name("voice-download".into()).spawn(fetch) {
            *self.shared.fetching.lock() = false;
            self.set(Readiness::Failed(format!("it couldn't start: {e}.")));
        }
    }

    /// Files being fetched go on coming, since they're small, and stay for when it's on again.
    pub fn turn_off(&self) {
        if std::mem::replace(&mut *self.shared.on.lock(), false) {
            let _ = self.shared.tell.try_send(());
        }
    }

    /// Takes effect from the next text each voice is given on: the next reply, or the rest of one still being written.
    pub fn set_speed(&self, speed: Speed) {
        *self.shared.speed.lock() = speed;
    }

    pub fn speed(&self) -> Speed {
        *self.shared.speed.lock()
    }

    fn fetch(&self) -> Result<(), String> {
        let mut progress = |now: Progress| {
            #[expect(clippy::cast_precision_loss, reason = "a bar's width needs nothing like 2^24 steps")]
            let done = now.done_bytes as f32 / now.total_bytes.max(1) as f32;
            self.set(Readiness::Downloading(Some(done)));
            ControlFlow::Continue(())
        };
        match MODEL.download(&self.shared.model_dir, &self.shared.from, &mut progress) {
            Ok(Fetched::Done | Fetched::Stopped) => Ok(()),
            Err(e) => Err(e.why(self.shared.here)),
        }
    }

    pub fn ready(&self) -> Readiness {
        if !*self.shared.on.lock() {
            return Readiness::NotOn;
        }
        self.shared.ready.lock().clone()
    }

    /// Says that [`Self::ready`] changed. It holds one signal at a time, so changes nobody has looked at gather into
    /// one.
    pub fn changed(&self) -> &flume::Receiver<()> {
        &self.shared.changed
    }

    fn set(&self, ready: Readiness) {
        let mut now = self.shared.ready.lock();
        if *now != ready {
            *now = ready;
            let _ = self.shared.tell.try_send(());
        }
    }

    /// Loads Phonon the first time it has something to read, once its files are here.
    pub fn voice(&self) -> Spoken {
        let speaking = (!self.shared.silent).then(|| self.speaking().ok()).flatten();
        Spoken { speaking, voices: self.clone(), speed: Speed::default(), never: flume::bounded(0) }
    }

    /// A voice of its own, which loads Phonon the first time it has something to read.
    pub(crate) fn speaking(&self) -> std::io::Result<Speaking> {
        let dir = MODEL.dir(&self.shared.model_dir);
        Speaking::start(move || Phonon::load(&dir))
    }

    /// The files went, or never came, so they're fetched again.
    pub(crate) fn couldnt_load(&self, e: &phonon::PhononError) {
        self.set(Readiness::Failed(format!("it couldn't load: {e}.")));
    }

    /// Reads nothing out, as in a test.
    pub(crate) fn is_silent(&self) -> bool {
        self.shared.silent
    }
}

pub struct Spoken {
    /// `None` when its thread couldn't start, so it reads nothing.
    speaking: Option<Speaking>,
    voices: Voices,
    /// Starts at the default, as the thread does.
    speed: Speed,
    never: (flume::Sender<Update>, flume::Receiver<Update>),
}

impl Voice for Spoken {
    type Said = Update;

    fn act(&mut self, what: ToVoice) {
        let Some(speaking) = &self.speaking else { return };
        match what {
            ToVoice::Say { text, at, more } => {
                // Told before what's said, so the thread makes it at the speed chosen now.
                let speed = self.voices.speed();
                if std::mem::replace(&mut self.speed, speed) != speed {
                    speaking.set_speed(speed);
                }
                speaking.say(TextId(text.0), at, &more);
            }
            ToVoice::End(text) => speaking.end(TextId(text.0)),
            ToVoice::Stop => speaking.stop(),
        }
    }

    fn said(&self) -> flume::Receiver<Update> {
        match &self.speaking {
            Some(speaking) => speaking.updates(),
            // One that never ends, so reading out waits on the rest.
            None => self.never.1.clone(),
        }
    }

    fn read(&mut self, said: Update) -> Option<FromVoice> {
        let text = |text: TextId| VoiceText(text.0);
        match said {
            Update::Heard { text: said, through } => Some(FromVoice::Heard { text: text(said), through }),
            Update::Finished { text: said } => Some(FromVoice::Finished(text(said))),
            Update::Stopped { cut, never_started } => Some(FromVoice::Stopped {
                cut: cut.map(|(said, through)| (text(said), through)),
                never_started: never_started.into_iter().map(text).collect(),
            }),
            Update::Failed(SpeakingError::Load(e)) => {
                self.voices.couldnt_load(&e);
                None
            }
            // A phrase passed over, or speakers that stopped working, which open again for the next.
            // Or a speed the voice couldn't change to, so it speaks as it did.
            Update::Failed(SpeakingError::Phrase(_) | SpeakingError::Speakers(_) | SpeakingError::Speed(_)) => None,
        }
    }

    /// Whether it's ready, which is only once its files are here, so it never tries to load them meanwhile.
    fn ready(&self) -> bool {
        self.speaking.is_some() && self.voices.ready() == Readiness::Ready
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use client_core::conversation::Readiness;
    use fetching::serving::serve;

    use super::Voices;

    #[test]
    fn files_that_cant_be_fetched_say_why_and_are_fetched_again_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let server = serve(Vec::new()).unwrap();
        let voices = Voices::fetched_from(dir.path().join("phonon"), "this Mac", server.base.clone());
        let failed = |voices: &Voices| loop {
            voices.changed().recv_timeout(Duration::from_secs(10)).unwrap();
            if let Readiness::Failed(why) = voices.ready() {
                return why;
            }
        };

        assert_eq!(voices.ready(), Readiness::NotOn);
        voices.turn_on();
        assert_eq!(failed(&voices), "Hugging Face answered 404.");
        voices.turn_on();
        assert_eq!(failed(&voices), "Hugging Face answered 404.");
        assert_eq!(server.requests().len(), 2, "asked again");

        voices.turn_off();
        assert_eq!(voices.ready(), Readiness::NotOn, "off says so, whatever the files did");
        assert_eq!(server.requests().len(), 2, "turning it off fetches nothing");
    }
}
