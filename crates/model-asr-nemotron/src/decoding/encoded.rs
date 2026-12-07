use crate::EngineError;
use crate::parts::Tensor;
use crate::transducer::ENCODED;
use crate::windows::Steps;

pub(crate) struct Encoded {
    /// `ENCODED` rows of `steps` values.
    values: Vec<f32>,
    steps: usize,
    first: Steps,
    /// How many of its steps are audio, from the first.
    audio: Steps,
}

impl Encoded {
    /// The encoder's `encoder` and `encoder_length` outputs, for a window that starts at `first` in the recording.
    pub(crate) fn new(encoder: Tensor, length: &Tensor, first: Steps) -> Result<Self, EngineError> {
        let steps = match encoder.shape.as_slice() {
            [1, values, steps] if *values == ENCODED && encoder.values.len() == ENCODED * steps => *steps,
            shape => return Err(EngineError(format!("an encoder gave a shape of {shape:?}"))),
        };
        Ok(Self { values: encoder.values, steps, first, audio: Steps(length.whole()?.min(steps)) })
    }

    pub(crate) fn made_out(&self) -> Steps {
        Steps(self.first.0 + self.audio.0)
    }

    /// `at` is a place in the recording within the window's audio.
    pub(super) fn step(&self, at: Steps) -> Vec<f32> {
        let step = at.0 - self.first.0;
        (0..ENCODED).map(|value| self.values[value * self.steps + step]).collect()
    }
}
