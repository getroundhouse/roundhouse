//! Closing wakes capture apart from recognition, so neither a full queue nor a blocked model can delay letting go of
//! the microphone.

use std::collections::VecDeque;
use std::sync::Arc;

use parking_lot::Mutex;

use super::progress::Progress;
use super::recording::Input;
use crate::level::Meter;

/// Thirty seconds leaves room for model startup without letting a stuck recognizer accumulate audio indefinitely.
pub(super) const MAX_SAMPLES: usize = crate::Samples::from_secs(30).0;

#[derive(Clone)]
pub(super) struct Buffer {
    state: Arc<Mutex<State>>,
    wake: flume::Sender<()>,
    ready: flume::Receiver<()>,
    close: flume::Sender<()>,
    closed: flume::Receiver<()>,
    meter: Meter,
    pub(super) progress: Option<Arc<Progress>>,
}

struct State {
    audio: VecDeque<Vec<f32>>,
    samples: usize,
    accepting: bool,
    ending: Option<Input>,
    copy: Option<flume::Sender<Vec<f32>>>,
}

impl Buffer {
    /// `copy` is given all the audio that comes, what recognition never reaches included.
    pub(super) fn new(copy: Option<flume::Sender<Vec<f32>>>) -> Self {
        let (wake, ready) = flume::bounded(1);
        let (close, closed) = flume::bounded(1);
        let state = State { audio: VecDeque::new(), samples: 0, accepting: true, ending: None, copy };
        Self { state: Arc::new(Mutex::new(state)), wake, ready, close, closed, meter: Meter::new(), progress: None }
    }

    pub(super) fn audio(&self, audio: Vec<f32>) {
        let mut state = self.state.lock();
        if !state.accepting || audio.is_empty() {
            return;
        }
        if let Some(copy) = &state.copy {
            let _ = copy.try_send(audio.clone());
        }
        if audio.len() > MAX_SAMPLES - state.samples {
            self.finish(&mut state, Input::Backlog);
            return;
        }
        let peak = self.meter.hear(&audio);
        if let Some(progress) = &self.progress {
            progress.audio(audio.len(), peak);
        }
        state.samples += audio.len();
        state.audio.push_back(audio);
        let _ = self.wake.try_send(());
    }

    /// Stop keeps all accepted audio in order, and so does a microphone that stops by itself, so what was said into
    /// it isn't lost. A backlog and cancellation discard it, keeping only text already final. The terminal event has
    /// its own slot, so a full audio buffer cannot lose a stop or block its caller.
    pub(super) fn end(&self, ending: Input) {
        self.finish(&mut self.state.lock(), ending);
    }

    fn finish(&self, state: &mut State, ending: Input) {
        if !state.accepting {
            return;
        }
        state.accepting = false;
        if let Some(progress) = &self.progress {
            progress.closed();
        }
        state.copy = None;
        if matches!(ending, Input::Backlog | Input::Cancel) {
            state.audio.clear();
            state.samples = 0;
        }
        state.ending = Some(ending);
        let _ = self.close.try_send(());
        let _ = self.wake.try_send(());
    }

    pub(super) fn next(&self) -> Input {
        loop {
            if let Some(input) = self.take() {
                return input;
            }
            let _ = self.ready.recv();
        }
    }

    pub(super) fn take(&self) -> Option<Input> {
        let mut state = self.state.lock();
        if let Some(audio) = state.audio.pop_front() {
            state.samples -= audio.len();
            return Some(Input::Audio(audio));
        }
        state.ending.take()
    }

    pub(super) fn ready(&self) -> &flume::Receiver<()> {
        &self.ready
    }

    pub(super) fn accepting(&self) -> bool {
        self.state.lock().accepting
    }

    pub(super) fn closed(&self) -> &flume::Receiver<()> {
        &self.closed
    }

    pub(super) fn levels(&self) -> flume::Receiver<crate::Level> {
        self.meter.levels()
    }
}
