//! A model part run on ONNX Runtime.

use std::borrow::Cow;
use std::path::Path;

use ort::session::{Session, SessionInputValue};
use ort::value::{DynValue, TensorElementType, TensorRef};
use parking_lot::Mutex;

use super::inputs::{Kind, check};
use super::runtime::Runtime;
use crate::EngineError;
use crate::parts::{Input, Part, Tensor};

pub(super) struct OnnxPart {
    /// Live and whole passes share one encoder. Only the call into ONNX Runtime needs exclusive access.
    session: Mutex<Session>,
    takes: Vec<(String, Kind)>,
}

impl OnnxPart {
    /// `path` is an `.onnx` file, with any data it names beside it.
    pub(super) fn load(path: &Path, runtime: &Runtime) -> Result<Self, EngineError> {
        let failed =
            |e: &dyn std::fmt::Display| EngineError(format!("ONNX Runtime couldn't load {}: {e}", path.display()));
        let builder = Session::builder(runtime.environment()?).map_err(|e| failed(&e))?;
        let mut builder = match runtime.threads() {
            Some(threads) => builder.with_intra_threads(threads.get()).map_err(|e| failed(&e))?,
            None => builder,
        };
        let session = builder.commit_from_file(path).map_err(|e| failed(&e))?;
        let takes = session
            .inputs()
            .iter()
            .map(|input| (input.name().to_string(), kind(input.dtype().tensor_type())))
            .collect();
        Ok(Self { session: Mutex::new(session), takes })
    }
}

impl Part for OnnxPart {
    fn run(&self, inputs: &[Input<'_>], outputs: &[&str]) -> Result<Vec<Tensor>, EngineError> {
        check(&self.takes, inputs)?;
        let failed = |e: ort::Error| EngineError(format!("ONNX Runtime couldn't run the model: {e}"));
        let values = inputs.iter().map(value).collect::<Result<Vec<_>, _>>().map_err(failed)?;
        let mut session = self.session.lock();
        let made = session.run(values).map_err(failed)?;
        outputs
            .iter()
            .map(|name| {
                let value = made.get(name).ok_or_else(|| EngineError(format!("the model gave no {name}")))?;
                read(value, name)
            })
            .collect()
    }
}

fn value<'a>(input: &Input<'a>) -> Result<(Cow<'static, str>, SessionInputValue<'a>), ort::Error> {
    let (name, value) = match *input {
        Input::Floats { name, values, shape } => (name, TensorRef::from_array_view((shape, values))?.into()),
        Input::Ints { name, values, shape } => (name, TensorRef::from_array_view((shape, values))?.into()),
    };
    Ok((Cow::Borrowed(name), value))
}

fn kind(element: Option<TensorElementType>) -> Kind {
    match element {
        Some(TensorElementType::Float32) => Kind::Floats,
        Some(TensorElementType::Int32) => Kind::Ints,
        _ => Kind::Other,
    }
}

/// An output of 32-bit floats, or of a count as a 32- or 64-bit integer.
fn read(value: &DynValue, name: &str) -> Result<Tensor, EngineError> {
    let failed = |e: ort::Error| EngineError(format!("couldn't read {name}: {e}"));
    let (shape, values) = match value.dtype().tensor_type() {
        Some(TensorElementType::Float32) => {
            let (shape, values) = value.try_extract_tensor::<f32>().map_err(failed)?;
            (shape, values.to_vec())
        }
        Some(TensorElementType::Int32) => {
            let (shape, values) = value.try_extract_tensor::<i32>().map_err(failed)?;
            (shape, values.iter().map(|&n| count(i64::from(n))).collect())
        }
        Some(TensorElementType::Int64) => {
            let (shape, values) = value.try_extract_tensor::<i64>().map_err(failed)?;
            (shape, values.iter().map(|&n| count(n)).collect())
        }
        other => return Err(EngineError(format!("{name} is {other:?}, where floats or a count were expected"))),
    };
    let shape = shape.iter().map(|&d| usize::try_from(d)).collect::<Result<_, _>>();
    let shape = shape.map_err(|_| EngineError(format!("{name} has a dimension of no length")))?;
    Ok(Tensor { values, shape })
}

#[expect(clippy::cast_precision_loss, reason = "a count or a token's number, far below 2^24")]
fn count(value: i64) -> f32 {
    value as f32
}
