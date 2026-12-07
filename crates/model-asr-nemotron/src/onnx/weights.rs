//! Reading the decoder's and joint's weights out of the `.safetensors` file every platform shares, under `NeMo`'s
//! names, in `PyTorch`'s layout.

use std::path::Path;

use safetensors::{Dtype, SafeTensors};

use crate::EngineError;
use crate::half::f16_to_f32;
use crate::transducer::{ENCODED, GATES, HIDDEN, VOCAB_SIZE};
use crate::weights::{LstmLayer, Weights};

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
            let bias = input_bias.iter().zip(&hidden_bias).map(|(i, h)| i + h).collect();
            Ok(LstmLayer {
                weight_ih: core_ml_gates(tensor(&named("weight_ih"), &[GATES, HIDDEN])?),
                weight_hh: core_ml_gates(tensor(&named("weight_hh"), &[GATES, HIDDEN])?),
                bias: core_ml_gates(bias),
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

/// `PyTorch` orders an LSTM's gates `[input, forget, cell, output]`, and [`LstmLayer`] Core ML's way, with the last two
/// the other way round.
fn core_ml_gates(mut gates: Vec<f32>) -> Vec<f32> {
    let block = gates.len() / 4;
    let (cell, output) = gates[2 * block..].split_at_mut(block);
    cell.swap_with_slice(output);
    gates
}

#[cfg(test)]
mod tests {

    use safetensors::Dtype;
    use safetensors::tensor::TensorView;

    use super::core_ml_gates;
    use crate::transducer::{ENCODED, GATES, HIDDEN, VOCAB_SIZE};
    use crate::weights::Weights;
    use crate::weights::testing::{varied, write_core_ml};

    /// `weights` as `NeMo` names them, in `PyTorch`'s order of gates, each layer's bias halved between its two.
    fn nemo_tensors(weights: &Weights) -> Vec<(String, Vec<usize>, Vec<f32>)> {
        // Swapping the last two gates is its own inverse.
        let pytorch = core_ml_gates;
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
            let half: Vec<f32> = pytorch(layer.bias.clone()).iter().map(|bias| bias / 2.0).collect();
            tensors.push((named("weight_ih"), vec![GATES, HIDDEN], pytorch(layer.weight_ih.clone())));
            tensors.push((named("weight_hh"), vec![GATES, HIDDEN], pytorch(layer.weight_hh.clone())));
            tensors.push((named("bias_ih"), vec![GATES], half.clone()));
            tensors.push((named("bias_hh"), vec![GATES], half));
        }
        tensors
    }

    #[test]
    fn the_safetensors_and_core_mls_files_give_the_same_weights() {
        let weights = varied();
        let dir = tempfile::tempdir().unwrap();
        write_core_ml(dir.path(), &weights);
        let tensors = nemo_tensors(&weights);
        let bytes: Vec<(String, Vec<usize>, Vec<u8>)> = tensors
            .into_iter()
            .map(|(name, shape, values)| (name, shape, values.iter().flat_map(|v| v.to_le_bytes()).collect()))
            .collect();
        let views =
            bytes.iter().map(|(name, shape, data)| (name, TensorView::new(Dtype::F32, shape.clone(), data).unwrap()));
        let path = dir.path().join("weights.safetensors");
        std::fs::write(&path, safetensors::serialize(views, None).unwrap()).unwrap();

        let from_core_ml = Weights::from_core_ml(dir.path()).unwrap();
        let from_safetensors = Weights::from_safetensors(&path).unwrap();

        assert!(from_core_ml == weights, "Core ML's files give the weights written");
        assert!(from_safetensors == from_core_ml, "the safetensors file gives the same weights");
    }
}
