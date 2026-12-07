use std::path::Path;

use crate::EngineError;
use crate::transducer::{RustTransducer, Transducer};

#[cfg_attr(
    all(not(any(target_os = "macos", target_os = "ios")), not(test), not(feature = "testing")),
    expect(
        dead_code,
        reason = "only Core ML reads a part's inputs, on Apple's systems, but for the speech eval's memory of them"
    )
)]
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
    pub(crate) live: Box<dyn Part>,
    pub(crate) offline: Box<dyn Part>,
    pub(crate) transducer: Box<dyn Transducer>,
}

/// In the directory the engine loads from, as `crate::files` lists them.
pub(crate) const LIVE: &str = "coreml/nemotron_unified_encoder_streaming_70_2_5_int8.mlmodelc";
pub(crate) const OFFLINE: &str = "coreml/nemotron_unified_encoder_int8.mlmodelc";
pub(crate) const DECODER: &str = "coreml/nemotron_unified_decoder.mlmodelc";
pub(crate) const JOINT: &str = "coreml/nemotron_unified_joint_decision_single_step.mlmodelc";

impl Parts {
    pub(crate) fn load(dir: &Path) -> Result<Self, EngineError> {
        Ok(Self {
            live: load_encoder(&dir.join(LIVE))?,
            offline: load_encoder(&dir.join(OFFLINE))?,
            transducer: Box::new(RustTransducer::load(dir)?),
        })
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn load_encoder(path: &Path) -> Result<Box<dyn Part>, EngineError> {
    Ok(Box::new(crate::coreml::CoreMlPart::load(path)?))
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn load_encoder(_: &Path) -> Result<Box<dyn Part>, EngineError> {
    Err(EngineError("this model runs only on a Mac, an iPhone or an iPad".to_string()))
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
