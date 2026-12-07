#[cfg(any(target_os = "macos", target_os = "ios"))]
use std::path::Path;

use crate::EngineError;
use crate::transducer::Transducer;
use crate::windows::Window;

#[derive(Clone, Copy)]
pub(crate) enum Input<'a> {
    Floats { name: &'static str, values: &'a [f32], shape: &'a [usize] },
    Ints { name: &'static str, values: &'a [i32], shape: &'a [usize] },
}

/// Its values are first dimension first.
#[derive(Clone)]
pub(crate) struct Tensor {
    pub(crate) values: Vec<f32>,
    pub(crate) shape: Vec<usize>,
}

pub(crate) trait Part {
    /// Gives the outputs named in `outputs`, in their order.
    fn run(&self, inputs: &[Input<'_>], outputs: &[&str]) -> Result<Vec<Tensor>, EngineError>;
}

pub(crate) struct Parts {
    pub(crate) encoders: Encoders,
    pub(crate) transducer: Box<dyn Transducer>,
}

/// The encoder, as a runtime runs it.
pub(crate) enum Encoders {
    /// Core ML's encoder: a function for [`Window::CORE_ML`], and one for a piece of `crate::engine::LONGEST`. Each
    /// takes audio padded to that length, and holds its attention fixed, since the Neural Engine runs only fixed
    /// shapes.
    #[cfg_attr(
        all(not(any(target_os = "macos", target_os = "ios")), not(test), not(feature = "testing")),
        expect(
            dead_code,
            reason = "Core ML's encoder, the one with a function for each pass, runs only on Apple's systems"
        )
    )]
    Fixed { live: Box<dyn Part>, offline: Box<dyn Part> },
    /// One encoder for both, which takes the audio as long as it is and is told each window's attention, so it takes
    /// any window.
    #[cfg_attr(
        all(any(target_os = "macos", target_os = "ios"), not(test), not(feature = "testing")),
        expect(dead_code, reason = "Apple's systems run the ONNX encoder only for tests and the speech eval")
    )]
    Windowed { encoder: Box<dyn Part>, window: Window },
}

impl Parts {
    /// The export in `dir`, with its Core ML encoder.
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub(crate) fn core_ml(dir: &Path) -> Result<Self, EngineError> {
        use crate::coreml::CoreMlPart;
        use crate::files::TRANSDUCER;
        use crate::files::core_ml::{ENCODER, LIVE_FUNCTION, OFFLINE_FUNCTION};
        use crate::transducer::RustTransducer;
        use crate::weights::Weights;

        let encoder = dir.join(ENCODER);
        Ok(Self {
            encoders: Encoders::Fixed {
                live: Box::new(CoreMlPart::load(&encoder, LIVE_FUNCTION)?),
                offline: Box::new(CoreMlPart::load(&encoder, OFFLINE_FUNCTION)?),
            },
            transducer: Box::new(RustTransducer::new(Weights::from_safetensors(&dir.join(TRANSDUCER.path))?)?),
        })
    }
}

impl Encoders {
    /// The live window.
    pub(crate) fn window(&self) -> Window {
        match self {
            Self::Fixed { .. } => Window::CORE_ML,
            Self::Windowed { window, .. } => *window,
        }
    }

    /// The same encoders, each made by `wrap` out of what it was.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn wrapped(self, wrap: impl Fn(Box<dyn Part>) -> Box<dyn Part>) -> Self {
        match self {
            Self::Fixed { live, offline } => Self::Fixed { live: wrap(live), offline: wrap(offline) },
            Self::Windowed { encoder, window } => Self::Windowed { encoder: wrap(encoder), window },
        }
    }
}

impl Tensor {
    /// Its first value, which holds a count or a token's number.
    pub(crate) fn whole(&self) -> Result<usize, EngineError> {
        let value = self.values.first().copied().ok_or_else(|| EngineError("a part gave nothing".to_string()))?;
        if value.is_finite() && value >= 0.0 {
            Ok(truncated(value))
        } else {
            Err(EngineError(format!("a part gave {value} for a count")))
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a count or a token's number, which a part gives as a whole number, checked above zero and finite"
)]
fn truncated(value: f32) -> usize {
    value as usize
}
