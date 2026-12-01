//! The model following the person's choice. Turned on, it downloads whatever of its files isn't here, then loads it on
//! the thread that hears what's dictated, so the first recording doesn't wait. Turned off, it stops a download, keeping
//! what's come, and lets go of the thread. Each step runs on a thread of its own, and changes how the model stands once
//! it's done, which [`Model::changed`] signals.

use std::path::Path;
use std::sync::{Arc, Weak};

use models::{ModelFiles, Progress};
use parking_lot::{Mutex, MutexGuard};

use super::readiness::{Failure, Readiness};
use super::{Setup, downloading, loading};
use crate::{AudioIn, Copied, Dictation, EngineError, Hints, Language, Recording, Update};

/// Dictation's model on this device, which every clone of shares.
#[derive(Clone)]
pub struct Model {
    pub(super) shared: Arc<Shared>,
}

pub(super) struct Shared {
    pub(super) setup: Setup,
    pub(super) state: Mutex<State>,
    /// Each hold one signal at a time, so changes nobody has looked at gather into one.
    tell: flume::Sender<()>,
    changed: flume::Receiver<()>,
    tell_progress: flume::Sender<()>,
    progressed: flume::Receiver<()>,
}

pub(super) struct State {
    /// Whether the person has it on.
    on: bool,
    readiness: Readiness,
    /// The thread that hears what's dictated, while the model is preparing or ready.
    dictation: Option<Dictation>,
    /// Which load [`Self::dictation`]'s is, while it's still loading.
    loading: Option<u64>,
    /// A thread still loading the model when it was turned off, with which load it is, kept until that load ends, so
    /// turning it on meanwhile takes it rather than loading a second copy beside it.
    pub(super) letting_go: Option<(Dictation, u64)>,
    /// How many loads have been started, so each is told apart.
    loads: u64,
    /// How much of the model is here while it's being downloaded, once the download has said.
    progress: Option<Progress>,
    /// Whether its files are being deleted.
    pub(super) deleting: bool,
    /// How much of it is on this device, as of the last time this changed that, so nothing reads the disk to draw it.
    bytes_on_disk: u64,
    /// Which attempt at making it ready is under way. A step of an earlier one stops, and what it says is dropped.
    pub(super) attempt: u64,
}

impl Model {
    /// The model `setup` says. It's off, and nothing is downloaded or loaded, until [`Self::turn_on`].
    pub fn new(setup: Setup) -> Self {
        let bytes_on_disk = models::bytes_on_disk(&setup.dir);
        let (tell, changed) = flume::bounded(1);
        let (tell_progress, progressed) = flume::bounded(1);
        let state = Mutex::new(State {
            on: false,
            readiness: Readiness::Off,
            dictation: None,
            loading: None,
            letting_go: None,
            loads: 0,
            progress: None,
            deleting: false,
            bytes_on_disk,
            attempt: 0,
        });
        Self { shared: Arc::new(Shared { setup, state, tell, changed, tell_progress, progressed }) }
    }

    /// Turns it on, as the person did: downloads whatever of it isn't here, then loads it. While its files are being
    /// deleted, that waits until they're gone.
    pub fn turn_on(&self) {
        let mut state = self.shared.state.lock();
        state.on = true;
        if matches!(state.readiness, Readiness::Off) && !state.deleting {
            self.prepare(&mut state);
        }
    }

    /// Turns it off, as the person did: stops a download, keeping what's come, and lets go of the thread that hears
    /// what's dictated, and with it the model. A thread still loading the model is let go of once it's loaded, and
    /// turning it on again meanwhile takes it, so there's never a second copy beside it.
    pub fn turn_off(&self) {
        let mut state = self.shared.state.lock();
        state.on = false;
        self.stop(&mut state);
    }

    /// Tries again after a failure.
    pub fn retry(&self) {
        let mut state = self.shared.state.lock();
        if matches!(state.readiness, Readiness::Failed(_)) {
            self.prepare(&mut state);
        }
    }

    pub fn readiness(&self) -> Readiness {
        self.shared.state.lock().readiness.clone()
    }

    /// Whether recordings can be heard.
    pub fn is_ready(&self) -> bool {
        matches!(self.shared.state.lock().readiness, Readiness::Ready)
    }

    /// How much of the model is here while it's being downloaded, once the download has said, and nothing otherwise.
    pub fn progress(&self) -> Option<Progress> {
        self.shared.state.lock().progress
    }

    /// How much of the model is on this device, whole or partly downloaded, whichever revision.
    pub fn bytes_on_disk(&self) -> u64 {
        self.shared.state.lock().bytes_on_disk
    }

    /// Whether its files are being deleted.
    pub fn is_deleting(&self) -> bool {
        self.shared.state.lock().deleting
    }

    /// Whether this device can run it.
    pub fn runs_here(&self) -> bool {
        (self.shared.setup.runs_here)()
    }

    /// The files it's made of.
    pub fn files(&self) -> ModelFiles {
        self.shared.setup.files
    }

    /// The folder every revision of its files is kept in.
    pub fn dir(&self) -> &Path {
        &self.shared.setup.dir
    }

    /// Says that how it stands changed: [`Self::readiness`], [`Self::bytes_on_disk`] or [`Self::is_deleting`].
    pub fn changed(&self) -> &flume::Receiver<()> {
        &self.shared.changed
    }

    /// Says that its download got further, as [`Self::progress`] says, apart from [`Self::changed`], so only what
    /// shows how far draws again.
    pub fn progressed(&self) -> &flume::Receiver<()> {
        &self.shared.progressed
    }

    /// Starts a recording, which hears `audio` in `language`, biased toward `hints`, once the model is ready, and
    /// what's heard of it, as [`Dictation::record`] does.
    pub fn record(
        &self,
        audio: AudioIn,
        hints: Hints,
        language: Language,
    ) -> Option<(Recording, flume::Receiver<Update>)> {
        let state = self.shared.state.lock();
        Self::ready(&state).map(|dictation| dictation.record(audio, hints, language))
    }

    /// The same, with a copy of its audio, as [`Dictation::record_copying`] gives one.
    pub fn record_copying(&self, audio: AudioIn, hints: Hints, language: Language) -> Option<Copied> {
        let state = self.shared.state.lock();
        Self::ready(&state).map(|dictation| dictation.record_copying(audio, hints, language))
    }

    fn ready(state: &State) -> Option<&Dictation> {
        state.dictation.as_ref().filter(|_| matches!(state.readiness, Readiness::Ready))
    }

    /// Starts a new attempt at making it ready: downloads whatever of it isn't here, or loads it if it's all here.
    fn prepare(&self, state: &mut State) {
        state.attempt += 1;
        let setup = &self.shared.setup;
        if !(setup.runs_here)() {
            return self.set(state, Readiness::DoesntRunHere);
        }
        if setup.files.is_here(&setup.dir) {
            return self.load(state);
        }
        // What's loading is from files a download is about to change.
        state.letting_go = None;
        match downloading::start(&self.shared, state.attempt) {
            Ok(()) => self.set(state, Readiness::Downloading),
            Err(e) => self.fail(state, Failure::Start(e)),
        }
    }

    /// Starts the thread that hears what's dictated, which loads the model now, so the first recording doesn't wait,
    /// or takes the one still loading it since it was turned off.
    pub(super) fn load(&self, state: &mut State) {
        if let Some((dictation, load)) = state.letting_go.take() {
            (state.dictation, state.loading) = (Some(dictation), Some(load));
            return self.set(state, Readiness::Preparing);
        }
        state.loads += 1;
        match loading::start(&self.shared, state.loads) {
            Ok(dictation) => {
                (state.dictation, state.loading) = (Some(dictation), Some(state.loads));
                self.set(state, Readiness::Preparing);
            }
            Err(e) => self.fail(state, Failure::Start(e)),
        }
    }

    /// That `load` has ended, as `loaded` says: the model is ready if it's still wanted, or why it couldn't be, and
    /// one loading since it was turned off is let go of now. What's let go of is given back, to drop once the state is
    /// unlocked.
    pub(super) fn loaded(&self, state: &mut State, load: u64, loaded: Result<(), EngineError>) -> Option<Dictation> {
        if state.letting_go.as_ref().is_some_and(|(_, letting_go)| *letting_go == load) {
            return state.letting_go.take().map(|(dictation, _)| dictation);
        }
        if state.loading != Some(load) {
            return None;
        }
        state.loading = None;
        match loaded {
            Ok(()) => self.set(state, Readiness::Ready),
            Err(e) => self.fail(state, Failure::Prepare(e)),
        }
        None
    }

    /// Stops whatever is under way, and lets go of the model, or of one still loading once it's loaded.
    pub(super) fn stop(&self, state: &mut State) {
        state.attempt += 1;
        let dictation = state.dictation.take();
        if let (Some(dictation), Some(load)) = (dictation, state.loading.take()) {
            state.letting_go = Some((dictation, load));
        }
        if !matches!(state.readiness, Readiness::Off) {
            self.set(state, Readiness::Off);
            self.reread_whats_on_disk(state);
        }
    }

    /// Follows the person's choice again, once deleting its files has stopped it.
    pub(super) fn follow_the_choice(&self, state: &mut State) {
        if state.on && matches!(state.readiness, Readiness::Off) {
            self.prepare(state);
        }
    }

    /// That it couldn't be made ready, and why. The client logs it, on the thread it reads it on, as it does what else
    /// goes wrong for the person.
    pub(super) fn fail(&self, state: &mut State, failure: Failure) {
        (state.dictation, state.loading) = (None, None);
        self.set(state, Readiness::Failed(Arc::new(failure)));
    }

    /// Changes how it stands. How far a download has got goes with it.
    pub(super) fn set(&self, state: &mut State, readiness: Readiness) {
        if !matches!(readiness, Readiness::Downloading) {
            state.progress = None;
        }
        state.readiness = readiness;
        self.changed_now();
    }

    pub(super) fn set_progress(&self, state: &mut State, progress: Progress) {
        state.progress = Some(progress);
        let _ = self.shared.tell_progress.try_send(());
    }

    /// Reads again how much of the model is on this device, once this has changed that.
    pub(super) fn reread_whats_on_disk(&self, state: &mut State) {
        state.bytes_on_disk = models::bytes_on_disk(&self.shared.setup.dir);
        self.changed_now();
    }

    pub(super) fn changed_now(&self) {
        let _ = self.shared.tell.try_send(());
    }

    /// The model, from what one of its steps holds, unless every clone of it has gone.
    pub(super) fn from(shared: &Weak<Shared>) -> Option<Self> {
        shared.upgrade().map(|shared| Self { shared })
    }

    /// Its state, for a step of `attempt`, unless another attempt has begun since.
    pub(super) fn state_for(&self, attempt: u64) -> Option<MutexGuard<'_, State>> {
        let state = self.shared.state.lock();
        (state.attempt == attempt).then_some(state)
    }
}
