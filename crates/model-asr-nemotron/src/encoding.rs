use std::borrow::Cow;

use crate::attention::{Pass, WindowInputs, steps_of};
use crate::decoding::Encoded;
use crate::engine::LONGEST;
use crate::mel::{MELS, Mel};
use crate::parts::{Encoders, Input, Part, Tensor};
use crate::prompt::Prompt;
use crate::windows::{Steps, Window};
use crate::{EngineError, Samples};

impl Encoders {
    /// What the encoder, given `prompt`, makes out of `audio`, which starts at `first` in the recording.
    pub(crate) fn encode(
        &self,
        mel: &Mel,
        pass: Pass,
        prompt: &Prompt,
        audio: &[f32],
        first: Steps,
    ) -> Result<Encoded, EngineError> {
        let (part, padded, windowed) = match self {
            Self::Fixed { live, offline } => {
                let (part, length) = match pass {
                    Pass::Live { .. } => (live, Window::CORE_ML.audio()),
                    Pass::Whole => (offline, LONGEST),
                };
                if audio.len() > length.0 {
                    return Err(EngineError(format!("{} samples won't fit in {}", audio.len(), length.0)));
                }
                let mut padded = vec![0.0; length.0];
                padded[..audio.len()].copy_from_slice(audio);
                (part, Cow::Owned(padded), false)
            }
            Self::Windowed { encoder, .. } => (encoder, Cow::Borrowed(audio), true),
        };
        let features = mel.features(&padded, Samples(audio.len()));
        let window = windowed.then(|| WindowInputs::new(pass, steps_of(features.frames)));
        let audio_frames = i32::try_from(features.audio_frames).map_err(|_| EngineError("too long".to_string()))?;
        let (mel_shape, audio_frames, prompt_id) = ([1, MELS, features.frames], [audio_frames], [prompt.number]);
        let mut inputs = vec![
            Input::Floats { name: "mel", values: &features.values, shape: &mel_shape },
            Input::Ints { name: "mel_length", values: &audio_frames, shape: &[1] },
            Input::Ints { name: "prompt_id", values: &prompt_id, shape: &[1] },
        ];
        inputs.extend(window.iter().flat_map(WindowInputs::inputs));
        run(&**part, &inputs, first)
    }
}

fn run(part: &dyn Part, inputs: &[Input<'_>], first: Steps) -> Result<Encoded, EngineError> {
    let outputs = part.run(inputs, &["encoder", "encoder_length"])?;
    let [made_out, length] =
        <[Tensor; 2]>::try_from(outputs).map_err(|_| EngineError("an encoder didn't give both outputs".into()))?;
    Encoded::new(made_out, &length, first)
}
