//! The prediction and joint networks' weights, as the Rust transducer runs them, read out of the `.safetensors` file
//! every platform shares, under `NeMo`'s names, in `PyTorch`'s layout.

use std::path::Path;

use safetensors::{Dtype, SafeTensors};

use crate::EngineError;
use crate::half::f16_to_f32;
use crate::transducer::{ENCODED, GATES, HIDDEN, VOCAB_SIZE};

/// Each matrix is row-major, a row for each output, as `crate::linear::linear_rows` takes it.
#[derive(Debug, PartialEq)]
pub(crate) struct Weights {
    /// A row of `HIDDEN` for each token.
    pub(crate) embed: Vec<f32>,
    pub(crate) layers: [LstmLayer; 2],
    pub(crate) enc_weight: Vec<f32>,
    pub(crate) enc_bias: Vec<f32>,
    pub(crate) pred_weight: Vec<f32>,
    pub(crate) pred_bias: Vec<f32>,
    pub(crate) out_weight: Vec<f32>,
    pub(crate) out_bias: Vec<f32>,
}

/// Its four gates are in `PyTorch`'s order, `[input, forget, cell, output]`, a block of `HIDDEN` rows each.
#[derive(Debug, PartialEq)]
pub(crate) struct LstmLayer {
    pub(crate) weight_ih: Vec<f32>,
    pub(crate) weight_hh: Vec<f32>,
    /// The input's and the hidden state's biases, added.
    pub(crate) bias: Vec<f32>,
}

impl Weights {
    pub(crate) fn from_safetensors(path: &Path) -> Result<Self, EngineError> {
        let bytes = std::fs::read(path).map_err(|e| EngineError(format!("couldn't read {}: {e}", path.display())))?;
        let file = SafeTensors::deserialize(&bytes)
            .map_err(|e| EngineError(format!("{} isn't a safetensors file: {e}", path.display())))?;
        let tensor = |name: &str, shape: &[usize]| read(&file, name, shape);
        let layer = |n: usize| -> Result<LstmLayer, EngineError> {
            let named = |what: &str| format!("decoder.prediction.dec_rnn.lstm.{what}_l{n}");
            let input_bias = tensor(&named("bias_ih"), &[GATES])?;
            let hidden_bias = tensor(&named("bias_hh"), &[GATES])?;
            Ok(LstmLayer {
                weight_ih: tensor(&named("weight_ih"), &[GATES, HIDDEN])?,
                weight_hh: tensor(&named("weight_hh"), &[GATES, HIDDEN])?,
                bias: input_bias.iter().zip(&hidden_bias).map(|(i, h)| i + h).collect(),
            })
        };
        Ok(Self {
            embed: tensor("decoder.prediction.embed.weight", &[VOCAB_SIZE, HIDDEN])?,
            layers: [layer(0)?, layer(1)?],
            enc_weight: tensor("joint.enc.weight", &[HIDDEN, ENCODED])?,
            enc_bias: tensor("joint.enc.bias", &[HIDDEN])?,
            pred_weight: tensor("joint.pred.weight", &[HIDDEN, HIDDEN])?,
            pred_bias: tensor("joint.pred.bias", &[HIDDEN])?,
            out_weight: tensor("joint.joint_net.2.weight", &[VOCAB_SIZE, HIDDEN])?,
            out_bias: tensor("joint.joint_net.2.bias", &[VOCAB_SIZE])?,
        })
    }
}

/// Its values, of 32- or 16-bit floats, as `f32`s.
#[expect(clippy::wildcard_enum_match_arm, reason = "an export keeps its weights as 32- or 16-bit floats")]
fn read(file: &SafeTensors<'_>, name: &str, shape: &[usize]) -> Result<Vec<f32>, EngineError> {
    let bad = |why: String| EngineError(format!("weight {name}: {why}"));
    let tensor = file.tensor(name).map_err(|e| bad(e.to_string()))?;
    if tensor.shape() != shape {
        return Err(bad(format!("its shape is {:?}, not {shape:?}", tensor.shape())));
    }
    let data = tensor.data();
    match tensor.dtype() {
        Dtype::F32 => Ok(data.as_chunks::<4>().0.iter().map(|&bytes| f32::from_le_bytes(bytes)).collect()),
        Dtype::F16 => Ok(data.as_chunks::<2>().0.iter().map(|&bytes| f16_to_f32(u16::from_le_bytes(bytes))).collect()),
        Dtype::BF16 => Ok(data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&bytes| f32::from_bits(u32::from(u16::from_le_bytes(bytes)) << 16))
            .collect()),
        other => Err(bad(format!("it's {other:?}, not a float"))),
    }
}

#[cfg(test)]
mod tests {
    use safetensors::Dtype;
    use safetensors::tensor::TensorView;

    use super::{LstmLayer, Weights};
    use crate::transducer::{ENCODED, GATES, HIDDEN, VOCAB_SIZE};

    /// Weights whose values vary, so a value read from the wrong place shows, each a normal `fp16` that halves
    /// exactly.
    fn varied() -> Weights {
        let mut next = 0_u32;
        let mut values = |count: usize| -> Vec<f32> {
            (0..count)
                .map(|_| {
                    next += 1;
                    // Exponents from 2^-9 to 2^5, and every mantissa, with either sign.
                    let bits = (next % 0x3c00 + 0x1800) | ((next & 1) << 15);
                    f32::from_bits(((bits & 0x8000) << 16) | (((bits >> 10) & 0x1f) + 112) << 23 | (bits & 0x3ff) << 13)
                })
                .collect()
        };
        let mut layer =
            || LstmLayer { weight_ih: values(GATES * HIDDEN), weight_hh: values(GATES * HIDDEN), bias: values(GATES) };
        let layers = [layer(), layer()];
        Weights {
            embed: values(VOCAB_SIZE * HIDDEN),
            layers,
            enc_weight: values(HIDDEN * ENCODED),
            enc_bias: values(HIDDEN),
            pred_weight: values(HIDDEN * HIDDEN),
            pred_bias: values(HIDDEN),
            out_weight: values(VOCAB_SIZE * HIDDEN),
            out_bias: values(VOCAB_SIZE),
        }
    }

    /// `weights` as the export writes them: under `NeMo`'s names, in `fp16`, each layer's bias halved between its two.
    fn nemo_tensors(weights: &Weights) -> Vec<(String, Vec<usize>, Vec<f32>)> {
        let mut tensors = vec![
            ("decoder.prediction.embed.weight".to_string(), vec![VOCAB_SIZE, HIDDEN], weights.embed.clone()),
            ("joint.enc.weight".to_string(), vec![HIDDEN, ENCODED], weights.enc_weight.clone()),
            ("joint.enc.bias".to_string(), vec![HIDDEN], weights.enc_bias.clone()),
            ("joint.pred.weight".to_string(), vec![HIDDEN, HIDDEN], weights.pred_weight.clone()),
            ("joint.pred.bias".to_string(), vec![HIDDEN], weights.pred_bias.clone()),
            ("joint.joint_net.2.weight".to_string(), vec![VOCAB_SIZE, HIDDEN], weights.out_weight.clone()),
            ("joint.joint_net.2.bias".to_string(), vec![VOCAB_SIZE], weights.out_bias.clone()),
        ];
        for (n, layer) in weights.layers.iter().enumerate() {
            let named = |what: &str| format!("decoder.prediction.dec_rnn.lstm.{what}_l{n}");
            let half: Vec<f32> = layer.bias.iter().map(|bias| bias / 2.0).collect();
            tensors.push((named("weight_ih"), vec![GATES, HIDDEN], layer.weight_ih.clone()));
            tensors.push((named("weight_hh"), vec![GATES, HIDDEN], layer.weight_hh.clone()));
            tensors.push((named("bias_ih"), vec![GATES], half.clone()));
            tensors.push((named("bias_hh"), vec![GATES], half));
        }
        tensors
    }

    /// The `fp16` that's exactly `value`, which has to be zero or a normal `fp16`.
    fn f16_bits(value: f32) -> u16 {
        if value == 0.0 {
            return 0;
        }
        let bits = value.to_bits();
        let exponent = ((bits >> 23) & 0xff) - 112;
        assert!((1..31).contains(&exponent) && bits.trailing_zeros() >= 13, "{value} isn't a normal fp16");
        u16::try_from(((bits >> 16) & 0x8000) | (exponent << 10) | ((bits >> 13) & 0x3ff)).unwrap()
    }

    #[test]
    fn the_exports_safetensors_give_the_weights_written_into_them_and_one_missing_a_tensor_is_refused() {
        let weights = varied();
        let tensors: Vec<(String, Vec<usize>, Vec<u8>)> = nemo_tensors(&weights)
            .into_iter()
            .map(|(name, shape, values)| {
                (name, shape, values.iter().flat_map(|&v| f16_bits(v).to_le_bytes()).collect())
            })
            .collect();
        let dir = tempfile::tempdir().unwrap();
        let write = |path: &std::path::Path, tensors: &[(String, Vec<usize>, Vec<u8>)]| {
            let views = tensors
                .iter()
                .map(|(name, shape, data)| (name, TensorView::new(Dtype::F16, shape.clone(), data).unwrap()));
            std::fs::write(path, safetensors::serialize(views, None).unwrap()).unwrap();
        };
        let whole = dir.path().join("transducer.safetensors");
        let missing = dir.path().join("missing.safetensors");
        write(&whole, &tensors);
        write(&missing, &tensors[1..]);

        assert!(Weights::from_safetensors(&whole).unwrap() == weights, "they're the weights written");
        assert!(Weights::from_safetensors(&missing).is_err(), "the embedding isn't there");
    }
}
