use std::sync::Arc;
use std::time::Duration;

use flume::RecvTimeoutError;

use super::buffer::Buffer;
use super::capture::{self, Capture, Open};
use super::hearing;
use super::progress::Progress;
use super::recording::{Cancelled, Recording, Update};
use crate::{AudioIn, DictationError, Engine, EngineError, Hints, Language};

type Load = Box<dyn FnMut() -> Result<Box<dyn Engine>, EngineError> + Send>;

/// The engine stays loaded between recordings until `keep_for` passes unused. Dropping this ends the thread
/// after the current recording.
pub struct Dictation {
    requests: flume::Sender<Request>,
}

pub struct Copied {
    pub recording: Recording,
    pub updates: flume::Receiver<Update>,
    /// At [`crate::SAMPLE_RATE`].
    pub audio: flume::Receiver<Vec<f32>>,
}

enum Request {
    Record(Asked),
    Prepare(flume::Sender<Result<(), EngineError>>),
}

struct Asked {
    audio: AudioIn,
    hints: Hints,
    language: Language,
    input: Buffer,
    updates: flume::Sender<Update>,
    cancelled: Cancelled,
}

impl Dictation {
    /// Calls `load` the first time a recording needs the engine, and again after letting go of it, once it has gone
    /// `keep_for` without a recording.
    pub fn start(
        load: impl FnMut() -> Result<Box<dyn Engine>, EngineError> + Send + 'static,
        keep_for: Duration,
    ) -> std::io::Result<Self> {
        Self::with_capture(load, keep_for, Arc::new(capture::microphone))
    }

    pub(super) fn with_capture(
        load: impl FnMut() -> Result<Box<dyn Engine>, EngineError> + Send + 'static,
        keep_for: Duration,
        capture: Open,
    ) -> std::io::Result<Self> {
        let (requests, asked) = flume::unbounded();
        let load: Load = Box::new(load);
        std::thread::Builder::new()
            .name("dictation".to_string())
            .spawn(move || run(load, &asked, keep_for, &capture))?;
        Ok(Self { requests })
    }

    /// Once an earlier recording has finished, the microphone is opened first, and then the engine loaded if it isn't.
    /// Audio waiting to be heard is bounded, and a recording that outruns it ends with
    /// [`DictationError::AudioBacklog`].
    pub fn record(&self, audio: AudioIn, hints: Hints, language: Language) -> (Recording, flume::Receiver<Update>) {
        self.record_to(Buffer::new(None), audio, hints, language)
    }

    /// Collect progress for the field, even when the trace is sampled out. Evaluations and other callers
    /// that never watch a recording can skip the work on the microphone thread with [`Self::record`].
    /// Pass an unbounded channel to keep the input as in [`Self::record_copying`].
    pub fn record_with_diagnostics(
        &self,
        audio: AudioIn,
        hints: Hints,
        language: Language,
        copy: Option<flume::Sender<Vec<f32>>>,
    ) -> (Recording, flume::Receiver<Update>) {
        let mut input = Buffer::new(copy);
        input.progress = Some(Progress::start(language));
        self.record_to(input, audio, hints, language)
    }

    /// Starts a recording, with a copy of all its audio as it comes: what the microphone gave before the recording was
    /// stopped, cancelled or failed, whether or not the engine got to it. The channel closes once the last of it has
    /// come.
    pub fn record_copying(&self, audio: AudioIn, hints: Hints, language: Language) -> Copied {
        let (copy, copied) = flume::unbounded();
        let (recording, updates) = self.record_to(Buffer::new(Some(copy)), audio, hints, language);
        Copied { recording, updates, audio: copied }
    }

    fn record_to(
        &self,
        input: Buffer,
        audio: AudioIn,
        hints: Hints,
        language: Language,
    ) -> (Recording, flume::Receiver<Update>) {
        let (updates, read) = flume::unbounded();
        let cancelled = Cancelled::default();
        let recording = Recording::new(input.clone(), audio.clone(), cancelled.clone());
        let asked = Asked { audio, hints, language, input, updates, cancelled };
        if let Err(flume::SendError(Request::Record(asked))) = self.requests.send(Request::Record(asked)) {
            let _ = asked.updates.send(Update::Failed(DictationError::Engine(stopped())));
        }
        (recording, read)
    }

    /// Loads the engine ahead of time, so the first recording doesn't wait. A recording being heard is heard first.
    pub fn prepare(&self) -> flume::Receiver<Result<(), EngineError>> {
        let (answer, read) = flume::bounded(1);
        if let Err(flume::SendError(Request::Prepare(answer))) = self.requests.send(Request::Prepare(answer)) {
            let _ = answer.send(Err(stopped()));
        }
        read
    }
}

fn stopped() -> EngineError {
    EngineError("dictation stopped".to_string())
}

fn run(mut load: Load, asked: &flume::Receiver<Request>, keep_for: Duration, capture: &Open) {
    super::priority::prioritize_speech();
    let mut engine = None;
    loop {
        match asked.recv_timeout(keep_for) {
            Ok(Request::Record(asked)) => {
                let _active = asked.input.progress.as_ref().map(|p| p.context.clone().attach());
                let (updates, cancelled) = (asked.updates.clone(), asked.cancelled.clone());
                let ended = match record(&mut engine, &mut load, asked, capture) {
                    Ok(Some(ending)) => Update::Ended(ending),
                    Ok(None) => continue,
                    Err(e) => Update::Failed(e),
                };
                // Nothing more is said of a cancelled recording, even of how it failed.
                cancelled.send_unless_set(&updates, ended);
            }
            Ok(Request::Prepare(answer)) => {
                let _ = answer.send(loaded(&mut engine, &mut load).map(|_| ()));
            }
            Err(RecvTimeoutError::Timeout) => engine = None,
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// `None` when it was cancelled, which can be while it waited behind another, or for the engine to load.
fn record(
    engine: &mut Option<Box<dyn Engine>>,
    load: &mut Load,
    asked: Asked,
    capture: &Open,
) -> Result<Option<crate::Ending>, DictationError> {
    let Asked { audio, hints, language, input, updates, cancelled } = asked;
    if cancelled.is_set() {
        return Ok(None);
    }
    // This guard releases capture on an engine error as well. Stop and cancellation wake capture directly even
    // while this thread is blocked in the model.
    let _microphone = match audio {
        AudioIn::Microphone(options) => {
            let (capture, device) = Capture::start(input.clone(), options, capture.clone())?;
            if let Some(device) = device {
                cancelled.send_unless_set(&updates, Update::Opened(device));
            }
            Some(capture)
        }
        #[cfg(any(test, feature = "testing"))]
        AudioIn::Fed => None,
        #[cfg(any(test, feature = "testing"))]
        AudioIn::FedFrom(opening) => {
            // A test that lets go of its opening without sending one ends the recording as cancelling does.
            let Ok(opened) = opening.recv() else { return Ok(None) };
            cancelled.send_unless_set(&updates, Update::Opened(opened?));
            None
        }
    };
    if cancelled.is_set() {
        return Ok(None);
    }
    let engine = loaded(engine, load)?;
    if cancelled.is_set() {
        return Ok(None);
    }
    hearing::hear(engine, &hints, language, &input, &updates, &cancelled)
}

/// One that fails to load is tried again next time.
fn loaded<'e>(engine: &'e mut Option<Box<dyn Engine>>, load: &mut Load) -> Result<&'e dyn Engine, EngineError> {
    let ready = match engine.take() {
        Some(ready) => ready,
        None => load()?,
    };
    Ok(&**engine.insert(ready))
}
