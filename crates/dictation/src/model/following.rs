//! The model following the person's choice. Each step runs on a new thread, and changes how the model stands
//! once it's done, which [`Model::changed`] signals.

use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::Instant;

use models::{ModelFiles, Progress};
use parking_lot::{Mutex, MutexGuard};

use super::diagnostics::Diagnostics;
use super::readiness::{Failure, Readiness};
use super::{RunsHere, Setup, downloading, finding, loading};
use crate::{AudioIn, Copied, Dictation, DoesntRunHere, EngineError, Hints, Language, Recording, Update};

/// Dictation's model on this device. Its clones share it.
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
    on: bool,
    readiness: Readiness,
    pub(super) diagnostics: Diagnostics,
    dictation: Option<Dictation>,
    /// The number of the load giving [`Self::dictation`], while it's still loading.
    loading: Option<u64>,
    /// A thread still loading the model when it was turned off, with which load it is, kept until that load ends, so
    /// turning it on meanwhile takes it rather than loading a second copy beside it.
    pub(super) letting_go: Option<(Dictation, u64)>,
    loads: u64,
    progress: Option<Progress>,
    pub(super) deleting: bool,
    /// As of the last time this changed it, so nothing reads the disk to draw it.
    bytes_on_disk: u64,
    /// A step of an earlier attempt stops, and what it says is dropped.
    pub(super) attempt: u64,
    /// `None` until it's found whether the model runs on this device, as [`RunsHere`] says.
    runs_here: Option<Result<(), DoesntRunHere>>,
    /// Whether a thread is finding that out.
    finding: bool,
}

impl Model {
    /// The model `setup` says. It's off, and nothing is downloaded or loaded, until [`Self::turn_on`]. Finding whether
    /// it runs here begins at once, so it's usually known by the time anything asks.
    pub fn new(setup: Setup) -> Self {
        let bytes_on_disk = models::bytes_on_disk(&setup.dir);
        let runs_here = match &setup.runs_here {
            RunsHere::Known(known) => Some(known.clone()),
            RunsHere::FoundOnAThread(_) => None,
        };
        let (tell, changed) = flume::bounded(1);
        let (tell_progress, progressed) = flume::bounded(1);
        let state = Mutex::new(State {
            on: false,
            readiness: Readiness::Off,
            diagnostics: Diagnostics::default(),
            dictation: None,
            loading: None,
            letting_go: None,
            loads: 0,
            progress: None,
            deleting: false,
            bytes_on_disk,
            attempt: 0,
            runs_here,
            finding: false,
        });
        let model = Self { shared: Arc::new(Shared { setup, state, tell, changed, tell_progress, progressed }) };
        // A thread that can't start now is started again once it's turned on, which says so if it still can't.
        let _ = model.find_whether_it_runs(&mut model.shared.state.lock());
        model
    }

    /// Turns the model on, downloading or loading it as needed. While its files are being deleted, that waits until
    /// they're gone.
    pub fn turn_on(&self) {
        let mut state = self.shared.state.lock();
        state.on = true;
        if matches!(state.readiness, Readiness::Off) && !state.deleting {
            self.prepare(&mut state);
        }
    }

    /// Stops a download, keeping what's come. A thread still loading the model is let go of once it's loaded, and
    /// turning it on again meanwhile takes it, so there's never a second copy.
    pub fn turn_off(&self) {
        let mut state = self.shared.state.lock();
        state.on = false;
        self.stop(&mut state);
    }

    pub fn retry(&self) {
        let mut state = self.shared.state.lock();
        if matches!(state.readiness, Readiness::Failed(_)) {
            self.prepare(&mut state);
        }
    }

    pub fn readiness(&self) -> Readiness {
        self.shared.state.lock().readiness.clone()
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.shared.state.lock().readiness, Readiness::Ready)
    }

    /// `None` unless it's being downloaded and the download has said.
    pub fn progress(&self) -> Option<Progress> {
        self.shared.state.lock().progress
    }

    /// How much of the model is on this device, whole or partly downloaded, whichever revision.
    pub fn bytes_on_disk(&self) -> u64 {
        self.shared.state.lock().bytes_on_disk
    }

    pub fn is_deleting(&self) -> bool {
        self.shared.state.lock().deleting
    }

    /// `None` until it's been found, which is while nothing that dictates should show.
    pub fn runs_here(&self) -> Option<Result<(), DoesntRunHere>> {
        self.shared.state.lock().runs_here.clone()
    }

    pub fn files(&self) -> ModelFiles {
        self.shared.setup.files
    }

    pub fn dir(&self) -> &Path {
        &self.shared.setup.dir
    }

    /// Says that how it stands changed: [`Self::readiness`], [`Self::bytes_on_disk`] or [`Self::is_deleting`].
    pub fn changed(&self) -> &flume::Receiver<()> {
        &self.shared.changed
    }

    /// Apart from [`Self::changed`], so only what shows how far draws again.
    pub fn progressed(&self) -> &flume::Receiver<()> {
        &self.shared.progressed
    }

    pub fn record(
        &self,
        audio: AudioIn,
        hints: Hints,
        language: Language,
    ) -> Option<(Recording, flume::Receiver<Update>)> {
        let state = self.shared.state.lock();
        Self::ready(&state).map(|dictation| dictation.record(audio, hints, language))
    }

    /// Like [`Self::record`], with progress for [`Recording::diagnostics`].
    pub fn record_with_diagnostics(
        &self,
        audio: AudioIn,
        hints: Hints,
        language: Language,
        copy: Option<flume::Sender<Vec<f32>>>,
    ) -> Option<(Recording, flume::Receiver<Update>)> {
        let state = self.shared.state.lock();
        Self::ready(&state).map(|dictation| dictation.record_with_diagnostics(audio, hints, language, copy))
    }

    pub fn record_copying(&self, audio: AudioIn, hints: Hints, language: Language) -> Option<Copied> {
        let state = self.shared.state.lock();
        Self::ready(&state).map(|dictation| dictation.record_copying(audio, hints, language))
    }

    fn ready(state: &State) -> Option<&Dictation> {
        state.dictation.as_ref().filter(|_| matches!(state.readiness, Readiness::Ready))
    }

    fn prepare(&self, state: &mut State) {
        state.diagnostics.preparing(Instant::now());
        state.attempt += 1;
        match state.runs_here.clone() {
            Some(Ok(())) => {}
            Some(Err(why)) => return self.set(state, Readiness::DoesntRunHere(why)),
            // Once it's found, the choice is followed again.
            None => return self.find_whether_it_runs(state).unwrap_or_else(|e| self.fail(state, Failure::Start(e))),
        }
        let setup = &self.shared.setup;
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

    /// Loads the model now, so the first recording doesn't wait.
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

    /// What's let go of is returned, to drop once the state is unlocked.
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

    pub(super) fn stop(&self, state: &mut State) {
        state.diagnostics.cancel_wait();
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

    /// Unless it's known, or a thread is finding it out already.
    fn find_whether_it_runs(&self, state: &mut State) -> std::io::Result<()> {
        let RunsHere::FoundOnAThread(find) = &self.shared.setup.runs_here else { return Ok(()) };
        if state.runs_here.is_some() || state.finding {
            return Ok(());
        }
        finding::start(&self.shared, Arc::clone(find))?;
        state.finding = true;
        Ok(())
    }

    pub(super) fn found(&self, state: &mut State, found: Result<(), DoesntRunHere>) {
        (state.runs_here, state.finding) = (Some(found), false);
        if !state.deleting {
            self.follow_the_choice(state);
        }
        self.changed_now();
    }

    pub(super) fn follow_the_choice(&self, state: &mut State) {
        if state.on && matches!(state.readiness, Readiness::Off) {
            self.prepare(state);
        }
    }

    /// The client logs it, as it does what else goes wrong for the person.
    pub(super) fn fail(&self, state: &mut State, failure: Failure) {
        (state.dictation, state.loading) = (None, None);
        self.set(state, Readiness::Failed(Arc::new(failure)));
    }

    pub(super) fn set(&self, state: &mut State, readiness: Readiness) {
        state.diagnostics.changed(&readiness, Instant::now());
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

    pub(super) fn reread_whats_on_disk(&self, state: &mut State) {
        state.bytes_on_disk = models::bytes_on_disk(&self.shared.setup.dir);
        self.changed_now();
    }

    pub(super) fn changed_now(&self) {
        let _ = self.shared.tell.try_send(());
    }

    pub(super) fn from(shared: &Weak<Shared>) -> Option<Self> {
        shared.upgrade().map(|shared| Self { shared })
    }

    /// `None` once another attempt has begun.
    pub(super) fn state_for(&self, attempt: u64) -> Option<MutexGuard<'_, State>> {
        let state = self.shared.state.lock();
        (state.attempt == attempt).then_some(state)
    }
}
